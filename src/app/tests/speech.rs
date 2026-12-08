//! Speech (`app::speech`): answers to spoken questions read aloud — by a
//! test's voice, which says what it is asked to as a few samples, onto a
//! test's output, which keeps what it is given — and stopped when the
//! reader asks; Keep listening waiting for Clew to finish; the speech
//! settings and models.

use super::*;
use crate::app::speech::{Blocked, Playing, Synthesizer};
use crate::app::voice::{Claim, ClaimedFor, ReadAloud, VoicePhase, VoicePrefs};
use clew_protocol::StreamOutcome;
use clew_voice::speaker::SayError;
use clew_voice::speech::{self, VoiceModel};
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

/// One sentence the test's voice was asked to say.
#[derive(Debug, Clone, PartialEq)]
struct Said {
    model: &'static str,
    text: String,
    lang: String,
    voice: i32,
    speed: f32,
}

/// A voice that says anything as a tenth of a second per word — or fails as
/// the test says — and keeps what it was asked.
#[derive(Default)]
struct Voice {
    said: Mutex<Vec<Said>>,
    /// The failure of what it is asked next, once.
    fail: Mutex<Option<SayError>>,
    /// The rate it speaks at; 1 kHz until a test says otherwise.
    rate: Mutex<u32>,
    /// The models it was asked to let go of, in turn.
    stopped: Mutex<Vec<&'static str>>,
    /// Parts it gives a sentence in: whole until a test says otherwise.
    parts: Mutex<usize>,
    /// What each part given was answered — whether more was wanted —, in
    /// turn: it gives no more of a sentence once told no.
    answered: Mutex<Vec<bool>>,
    /// The models it was asked to have loaded ahead, in turn.
    warmed: Mutex<Vec<&'static str>>,
}

impl Synthesizer for Voice {
    fn warm(&self, model: &'static VoiceModel, _dir: &Path) {
        self.warmed.lock().unwrap().push(model.id);
    }
    fn say(
        &self,
        model: &'static VoiceModel,
        _dir: &Path,
        text: &str,
        lang: &str,
        voice: i32,
        speed: f32,
        part: &mut dyn FnMut(Vec<f32>, u32) -> bool,
    ) -> Result<(), SayError> {
        if let Some(e) = self.fail.lock().unwrap().take() {
            return Err(e);
        }
        self.said.lock().unwrap().push(Said {
            model: model.id,
            text: text.into(),
            lang: lang.into(),
            voice,
            speed,
        });
        let words = text.split_whitespace().count().max(1);
        let rate = match *self.rate.lock().unwrap() {
            0 => 1000,
            rate => rate,
        };
        let mut samples = vec![0.25; words * 100 * rate as usize / 1000];
        // In parts, as a voice that streams gives them: as many as the test
        // says, alike in size but for the last — each sentence's samples
        // the tenth of its turn, so what is played shows whose they are.
        match *self.parts.lock().unwrap() {
            parts if parts > 1 && samples.len() > 1 => {
                let turn = self.said.lock().unwrap().len();
                samples.fill(turn as f32 / 10.0);
                for piece in samples.chunks(samples.len().div_ceil(parts)) {
                    let more = part(piece.to_vec(), rate);
                    self.answered.lock().unwrap().push(more);
                    if !more {
                        break;
                    }
                }
            }
            _ => {
                let more = part(samples, rate);
                self.answered.lock().unwrap().push(more);
            }
        }
        Ok(())
    }
    fn stop_while(&self, model: &'static VoiceModel, work: &mut dyn FnMut()) {
        self.stopped.lock().unwrap().push(model.id);
        work();
    }
}

impl Voice {
    fn texts(&self) -> Vec<String> {
        self.said
            .lock()
            .unwrap()
            .iter()
            .map(|s| s.text.clone())
            .collect()
    }
}

/// What the test's output was given, and how it says it is doing.
#[derive(Default)]
struct OutputScript {
    /// Samples given, sentence by sentence.
    played: Vec<usize>,
    /// The rate each was given at.
    rates: Vec<u32>,
    /// Samples it has played: the test says.
    progress: u64,
    /// What it was given that it has not played: taken by `take_rest`.
    rest: Vec<f32>,
    /// Whether all it was given has been played: the test says.
    idle: bool,
    error: Option<String>,
    opened: usize,
    /// There is no speaker to open.
    absent: bool,
    /// Held: the reader talks over Clew.
    paused: bool,
    /// Seconds of speech it says it has yet to play: the test says.
    queued: f32,
}

struct Output(Arc<Mutex<OutputScript>>);

impl Playing for Output {
    fn play(&self, samples: &[f32], rate: u32) {
        let mut script = self.0.lock().unwrap();
        script.played.push(samples.len());
        script.rates.push(rate);
        script.rest.extend_from_slice(samples);
        script.idle = false;
    }
    fn played(&self) -> u64 {
        self.0.lock().unwrap().progress
    }
    fn take_rest(&self) -> (Vec<f32>, u32) {
        (std::mem::take(&mut self.0.lock().unwrap().rest), 1000)
    }
    fn rate(&self) -> u32 {
        1000
    }
    fn queued_seconds(&self) -> f32 {
        self.0.lock().unwrap().queued
    }
    fn idle(&self) -> bool {
        self.0.lock().unwrap().idle
    }
    fn level(&self) -> f32 {
        0.4
    }
    fn error(&self) -> Option<String> {
        self.0.lock().unwrap().error.clone()
    }
    fn pause(&self) {
        self.0.lock().unwrap().paused = true;
    }
    fn resume(&self) {
        self.0.lock().unwrap().paused = false;
    }
}

/// Opens the test's output — or, `absent`, finds no speaker.
fn fake_output(script: Arc<Mutex<OutputScript>>) -> crate::app::speech::OpenOutput {
    Arc::new(move || {
        let mut s = script.lock().unwrap();
        if s.absent {
            return Err("no speaker or headphones are available".to_string());
        }
        s.opened += 1;
        Ok(Box::new(Output(script.clone())) as Box<dyn Playing>)
    })
}

/// Put `model`'s files where it is looked for: it is "downloaded".
fn install(app: &App, model: &VoiceModel) {
    let store = app.voice.store.clone().unwrap();
    for file in model.files {
        let path = speech::path(&store, model, file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"x").unwrap();
    }
}

/// An app with a models folder of its own, Supertonic 3 and Kokoro Chinese
/// "downloaded" — a voice for every language Clew is asked in — the test's
/// voice and output.
fn speech_app(tag: &str) -> (App, Arc<Voice>, Arc<Mutex<OutputScript>>) {
    let mut app = scanned_app(tag);
    let dir = test_dir(&format!("{tag}-models"));
    let _ = std::fs::remove_dir_all(&dir);
    app.voice.store = Some(clew_voice::models::Store::new(dir));
    app.voice.prefs = VoicePrefs::default();
    install(&app, speech::find("supertonic-3").unwrap());
    install(&app, speech::find("kokoro-v1.1-zh").unwrap());
    let voice = Arc::new(Voice::default());
    app.voice.speech.synthesizer = voice.clone();
    app.voice.speech.stall = (
        std::time::Duration::from_millis(50),
        std::time::Duration::from_millis(300),
    );
    let output = Arc::new(Mutex::new(OutputScript::default()));
    app.voice.speech.open_output = fake_output(output.clone());
    (app, voice, output)
}

/// A question asked by voice (`spoken`) or typed, its answer about to
/// stream on `stream`.
fn asked(app: &mut App, stream: u64, spoken: bool) {
    app.proj.ask_turns.push(crate::app::model::AskTurn {
        stream,
        question: "what does total do?".into(),
        spoken,
        streaming: true,
        ..Default::default()
    });
}

fn delta(app: &mut App, stream: u64, text: &str) {
    let task = app.on_ask_delta(stream, text.into());
    settle(app, task);
}

fn ended(app: &mut App, stream: u64, outcome: StreamOutcome) {
    let task = app.on_ask_stream_ended(stream, outcome);
    settle(app, task);
}

/// Wait out the tail the output is given once all is played, then tick.
fn all_played(app: &mut App, output: &Arc<Mutex<OutputScript>>) {
    output.lock().unwrap().idle = true;
    let task = app.update(Message::Voice(VoiceMsg::SpeakTick));
    settle(app, task);
    std::thread::sleep(std::time::Duration::from_millis(400));
    let task = app.update(Message::Voice(VoiceMsg::SpeakTick));
    settle(app, task);
}

/// An answer to a question that was said is said too, a sentence at a time
/// as it streams in — the last when the answer is over — in the reader's
/// voice and pace; code is said as words, a code block not at all. A typed
/// question's answer is not said, nor any with reading aloud turned off.
#[test]
fn a_spoken_answer_is_read_aloud_as_it_comes() {
    let (mut app, voice, output) = speech_app("speech-reads");
    app.voice.prefs.speed = 1.25;
    app.voice.prefs.voices.insert("supertonic-3".into(), 6);
    asked(&mut app, 1, true);
    delta(&mut app, 1, "`total()` adds every price.");
    assert!(voice.texts().is_empty(), "the sentence may still go on");
    delta(&mut app, 1, " Then it");
    assert_eq!(voice.texts(), ["total adds every price."]);
    assert_eq!(output.lock().unwrap().played, [400]);
    assert!(app.voice.speech.is_speaking());
    assert!(app.voice.takes_esc(), "Esc has it to stop");
    delta(&mut app, 1, " rounds.\n```python\nprint('not said')\n```\n");
    assert_eq!(voice.texts().len(), 1);
    ended(&mut app, 1, StreamOutcome::Done);
    assert_eq!(
        voice.texts(),
        ["total adds every price.", "Then it rounds."]
    );
    let said = voice.said.lock().unwrap().clone();
    assert!(
        said.iter().all(|s| s.model == "supertonic-3"
            && s.lang == "en"
            && s.voice == 6
            && s.speed == 1.25),
        "{said:?}"
    );
    assert_eq!(
        output.lock().unwrap().opened,
        1,
        "one output for the answer"
    );
    // Played, it closes.
    all_played(&mut app, &output);
    assert!(!app.voice.speech.is_speaking());
    assert!(!app.voice.takes_esc());
    // Typed: not said.
    asked(&mut app, 2, false);
    delta(&mut app, 2, "The total adds them. Then");
    ended(&mut app, 2, StreamOutcome::Done);
    assert_eq!(voice.texts().len(), 2);
    // Turned off: not said.
    let _ = app.update(Message::Voice(VoiceMsg::SetSpeak(ReadAloud::Never)));
    asked(&mut app, 3, true);
    delta(&mut app, 3, "The total adds them. Then");
    ended(&mut app, 3, StreamOutcome::Done);
    assert_eq!(voice.texts().len(), 2);
    // Every answer: a typed question's too.
    let _ = app.update(Message::Voice(VoiceMsg::SetSpeak(ReadAloud::Always)));
    asked(&mut app, 4, false);
    delta(&mut app, 4, "The total adds them. Then");
    assert_eq!(
        voice.texts().get(2).map(String::as_str),
        Some("The total adds them.")
    );
    // Turned back to spoken questions only, what was being read of a typed
    // one stops.
    let _ = app.update(Message::Voice(VoiceMsg::SetSpeak(ReadAloud::Spoken)));
    assert!(!app.voice.speech.is_speaking());
    let said = voice.texts().len();
    ended(&mut app, 4, StreamOutcome::Done);
    assert_eq!(voice.texts().len(), said);
}

/// An answer to a question said that will not be heard — reading aloud
/// off, no voice here to read it — does not open the card: put away, it
/// stays away, and was not to be put away by hand after every answer. Once
/// it is whole the pill says it was answered, for a moment, and Ask's mark
/// carries its dot until the card is opened. One heard is said of by
/// neither; nor one that came with the card open.
#[test]
fn an_answer_not_heard_leaves_the_card_away() {
    use crate::app::voice::HeardOutcome;
    let (mut app, voice, _output) = speech_app("speech-unheard");
    let english = speech::find("supertonic-3").unwrap();
    let answered = |app: &App| {
        app.voice.heard_fresh()
            && app
                .voice
                .heard
                .as_ref()
                .is_some_and(|h| h.outcome == HeardOutcome::Answered)
    };
    // Reading aloud off.
    app.voice.prefs.read_aloud = ReadAloud::Never;
    app.ask_view = AskView::Hidden;
    asked(&mut app, 1, true);
    delta(&mut app, 1, "The total adds them. Then");
    assert!(!app.ask_view.is_open(), "{:?}", app.ask_view);
    assert!(!answered(&app), "said before the answer is whole");
    delta(&mut app, 1, " it returns them.");
    ended(&mut app, 1, StreamOutcome::Done);
    assert!(!app.ask_view.is_open(), "{:?}", app.ask_view);
    assert!(answered(&app), "{:?}", app.voice.heard);
    assert!(app.proj.ask_unread);
    // Opened by the reader: read.
    let _ = app.update(Message::Ask(AskMsg::Open));
    assert!(!app.proj.ask_unread);
    // With the card open the answer is seen: nothing said of it.
    app.voice.heard = None;
    asked(&mut app, 2, true);
    delta(&mut app, 2, "The total adds them.");
    ended(&mut app, 2, StreamOutcome::Done);
    assert!(!answered(&app), "{:?}", app.voice.heard);
    // No voice here to read it.
    app.ask_view = AskView::Hidden;
    app.voice.prefs.read_aloud = ReadAloud::Spoken;
    let store = app.voice.store.clone().unwrap();
    std::fs::remove_dir_all(speech::dir(&store, english)).unwrap();
    asked(&mut app, 3, true);
    delta(&mut app, 3, "The total adds them. Then");
    assert!(!app.ask_view.is_open(), "{:?}", app.ask_view);
    ended(&mut app, 3, StreamOutcome::Done);
    assert!(!app.ask_view.is_open(), "{:?}", app.ask_view);
    assert!(voice.texts().is_empty(), "{:?}", voice.texts());
    assert!(answered(&app), "{:?}", app.voice.heard);
    // A typed question's answer, not read aloud: its card is open already,
    // and nothing is said of it on the pill when it is not.
    app.voice.heard = None;
    asked(&mut app, 4, false);
    delta(&mut app, 4, "The total adds them.");
    ended(&mut app, 4, StreamOutcome::Done);
    assert!(!answered(&app), "{:?}", app.voice.heard);
    // Heard: left to be heard.
    install(&app, english);
    asked(&mut app, 5, true);
    delta(&mut app, 5, "The total adds them. Then");
    assert_eq!(voice.texts(), ["The total adds them."]);
    ended(&mut app, 5, StreamOutcome::Done);
    assert!(!app.ask_view.is_open(), "{:?}", app.ask_view);
    assert!(!answered(&app), "{:?}", app.voice.heard);
    // A failure is the status bar's to say, with its way to ask again.
    app.voice.prefs.read_aloud = ReadAloud::Never;
    asked(&mut app, 6, true);
    ended(
        &mut app,
        6,
        StreamOutcome::Failed("no route to host".into()),
    );
    assert!(!app.ask_view.is_open(), "{:?}", app.ask_view);
    assert!(!answered(&app), "{:?}", app.voice.heard);
}

/// An agent step's text is said as it is written, not once it is whole: a
/// remark before tool calls is said through and taken out of the answer —
/// the tool calls show what it went on to do — and the answer the next step
/// writes is said from its first sentence, none of the remark again.
#[test]
fn a_steps_text_is_said_as_it_is_written() {
    let (mut app, voice, _output) = speech_app("speech-drafts");
    asked(&mut app, 1, true);
    let draft = |app: &mut App, text: &str| {
        let task = app.on_ask_draft(1, text.into());
        settle(app, task);
    };
    let draft_end = |app: &mut App, kept: bool| {
        let task = app.on_ask_draft_end(1, kept, false);
        settle(app, task);
    };
    // A remark, then its tool calls.
    draft(&mut app, "Let me look at the pricing code. Then");
    assert_eq!(
        voice.texts(),
        ["Let me look at the pricing code."],
        "said as it came"
    );
    assert_eq!(
        app.proj.ask_turns[0].answer_md, "Let me look at the pricing code. Then",
        "shown as it came"
    );
    draft_end(&mut app, false);
    assert_eq!(
        app.proj.ask_turns[0].answer_md, "",
        "the remark is not the answer"
    );
    assert!(app.proj.ask_turns[0].answer.is_empty());
    assert_eq!(voice.texts(), ["Let me look at the pricing code.", "Then"]);
    // The answer, written in the next step: said from its first sentence.
    draft(&mut app, "The total adds tax last. It rounds to cents. And");
    assert_eq!(
        voice.texts()[2..],
        ["The total adds tax last.", "It rounds to cents."]
    );
    draft_end(&mut app, true);
    assert_eq!(
        app.proj.ask_turns[0].answer_md,
        "The total adds tax last. It rounds to cents. And"
    );
    ended(&mut app, 1, StreamOutcome::Done);
    assert_eq!(voice.texts().last().map(String::as_str), Some("And"));
}

/// A step cut at its length is asked again, and writes the same text anew:
/// what the first try said is not said again, nor its unfinished sentence
/// said through — reading goes on from where the first try had come to.
#[test]
fn a_step_asked_again_is_not_said_twice() {
    let (mut app, voice, _output) = speech_app("speech-again");
    asked(&mut app, 1, true);
    let draft = |app: &mut App, text: &str| {
        let task = app.on_ask_draft(1, text.into());
        settle(app, task);
    };
    draft(&mut app, "The total adds tax last. It rounds to");
    assert_eq!(voice.texts(), ["The total adds tax last."]);
    let task = app.on_ask_draft_end(1, false, true);
    settle(&mut app, task);
    assert_eq!(app.proj.ask_turns[0].answer_md, "", "taken back");
    assert_eq!(
        voice.texts(),
        ["The total adds tax last."],
        "nothing said through"
    );
    // Asked again: the same text, whole this time.
    draft(&mut app, "The total adds tax last. It rounds to cents. And");
    let task = app.on_ask_draft_end(1, true, false);
    settle(&mut app, task);
    ended(&mut app, 1, StreamOutcome::Done);
    assert_eq!(
        voice.texts(),
        ["The total adds tax last.", "It rounds to cents.", "And"]
    );
}

/// Each sentence is said in its own language: French as French, Korean
/// and Greek by Supertonic, Chinese by its script — by Kokoro Chinese, once
/// it is here: until then not said, and the reader told where to get it,
/// once.
#[test]
fn each_sentence_is_said_in_its_language() {
    const GREEK: &str = "Η συνάρτηση προσθέτει όλες τις τιμές.";
    let (mut app, voice, _) = speech_app("speech-languages");
    let store = app.voice.store.clone().unwrap();
    speech::remove(&store, speech::find("kokoro-v1.1-zh").unwrap()).unwrap();
    asked(&mut app, 1, true);
    delta(
        &mut app,
        1,
        &format!(
            "La fonction calcule le total de chaque article. 합계를 구합니다. 计算总价。 {GREEK}"
        ),
    );
    ended(&mut app, 1, StreamOutcome::Done);
    let said = voice.said.lock().unwrap().clone();
    assert_eq!(
        said.iter()
            .map(|s| (s.lang.as_str(), s.model))
            .collect::<Vec<_>>(),
        [
            ("fr", "supertonic-3"),
            ("ko", "supertonic-3"),
            ("el", "supertonic-3")
        ]
    );
    assert!(app.status.contains("Kokoro Chinese"), "{}", app.status);
    // Said once a window.
    app.status.clear();
    asked(&mut app, 2, true);
    delta(&mut app, 2, "计算总价。");
    ended(&mut app, 2, StreamOutcome::Done);
    assert!(!app.status.contains("Kokoro"), "{}", app.status);
    // Here: said, in its own voice.
    install(&app, speech::find("kokoro-v1.1-zh").unwrap());
    asked(&mut app, 3, true);
    delta(&mut app, 3, "计算总价。");
    ended(&mut app, 3, StreamOutcome::Done);
    let last = voice.said.lock().unwrap().last().cloned().unwrap();
    let kokoro = speech::find("kokoro-v1.1-zh").unwrap();
    assert_eq!(
        (last.model, last.lang.as_str(), last.voice),
        ("kokoro-v1.1-zh", "zh", kokoro.default_voice)
    );
}

/// Esc, Stop, the button on the pill: Clew stops speaking, and says no
/// more of that answer as more of it comes. The voice key stops it and
/// listens. A new question, Clear, closing Ask: it stops too.
#[test]
fn speech_stops_when_the_reader_asks() {
    let (mut app, voice, _) = speech_app("speech-stops");
    // Esc.
    asked(&mut app, 1, true);
    delta(&mut app, 1, "The total adds every price. Then");
    assert!(app.voice.speech.is_speaking());
    let _ = app.update(key_press(
        keyboard::Key::Named(keyboard::key::Named::Escape),
        keyboard::Modifiers::empty(),
    ));
    assert!(!app.voice.speech.is_speaking());
    assert_eq!(app.status, "Stopped speaking");
    delta(&mut app, 1, " it rounds. And it returns.");
    ended(&mut app, 1, StreamOutcome::Done);
    assert_eq!(voice.texts().len(), 1, "no more of a hushed answer");
    // The pill's Stop.
    asked(&mut app, 2, true);
    delta(&mut app, 2, "The total adds every price. Then");
    let _ = app.update(Message::Voice(VoiceMsg::StopSpeaking));
    assert!(!app.voice.speech.is_speaking());
    // Ask's Stop, while the answer still comes.
    asked(&mut app, 3, true);
    delta(&mut app, 3, "The total adds every price. Then");
    assert!(app.voice.speech.is_speaking());
    ended(&mut app, 3, StreamOutcome::Stopped);
    assert!(!app.voice.speech.is_speaking());
    // The voice key: said over Clew, it stops and listens.
    app.voice.open_mic = |_, _| Err("no microphone is available".into());
    let model = app.voice.prefs.model();
    let store = app.voice.store.clone().unwrap();
    std::fs::create_dir_all(store.dir()).unwrap();
    std::fs::write(store.path(model), b"a model").unwrap();
    asked(&mut app, 4, true);
    delta(&mut app, 4, "The total adds every price. Then");
    assert!(app.voice.speech.is_speaking());
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(!app.voice.speech.is_speaking());
    assert!(
        app.status.contains("no microphone"),
        "it tried to listen: {}",
        app.status
    );
    // Closing Ask.
    asked(&mut app, 5, true);
    delta(&mut app, 5, "The total adds every price. Then");
    let _ = app.update(Message::Ask(AskMsg::Close));
    assert!(!app.voice.speech.is_speaking());
    // Clear.
    asked(&mut app, 6, true);
    delta(&mut app, 6, "The total adds every price. Then");
    let _ = app.update(Message::Ask(AskMsg::Clear));
    assert!(!app.voice.speech.is_speaking());
    // A sentence made after a stop is dropped when it comes: nothing plays.
    // Nor is it made on: the voice is told at its first part, and makes
    // no more of it — the next sentence waited for all of it.
    *voice.parts.lock().unwrap() = 3;
    voice.answered.lock().unwrap().clear();
    asked(&mut app, 7, true);
    let task = app.on_ask_delta(7, "The total adds every price. Then".into());
    let _ = app.update(Message::Voice(VoiceMsg::StopSpeaking));
    let before = voice.texts().len();
    settle(&mut app, task);
    assert_eq!(voice.texts().len(), before + 1, "it was begun");
    assert_eq!(*voice.answered.lock().unwrap(), [false], "and given up");
    assert!(!app.voice.speech.is_speaking(), "nothing played");
}

/// Not to be talked over, the microphone, on, opens once Clew has said
/// all of the answer — not while it speaks, which it would hear; the
/// reader stopping Clew opens it at once, as does an answer with nothing to
/// say.
#[test]
fn the_microphone_waits_for_clew_to_finish() {
    let (mut app, _voice, output) = speech_app("speech-mic-waits");
    // Not talked over: talked over, it listens through (below).
    app.voice.prefs.talk_over = false;
    let model = app.voice.prefs.model();
    let store = app.voice.store.clone().unwrap();
    std::fs::create_dir_all(store.dir()).unwrap();
    std::fs::write(store.path(model), b"a model").unwrap();
    app.voice.open_mic = |_, _| Ok(Box::new(Quiet) as Box<dyn crate::app::voice::Listening>);
    app.ask_view = AskView::Compact;
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(app.voice.is_listening(), "{}", app.status);
    asked(&mut app, 1, true);
    delta(&mut app, 1, "The total adds every price.");
    assert_eq!(app.voice.phase, VoicePhase::Idle, "not while Clew speaks");
    ended(&mut app, 1, StreamOutcome::Done);
    assert!(app.voice.speech.is_speaking());
    assert_eq!(app.voice.phase, VoicePhase::Idle, "not while Clew speaks");
    all_played(&mut app, &output);
    assert!(!app.voice.speech.is_speaking());
    assert!(
        matches!(app.voice.phase, VoicePhase::Listening { .. }),
        "{:?}",
        app.voice.phase
    );
    // Stopped by the reader: it listens at once.
    asked(&mut app, 2, true);
    delta(&mut app, 2, "The total adds every price. Then");
    assert_eq!(app.voice.phase, VoicePhase::Idle);
    let _ = app.update(Message::Voice(VoiceMsg::StopSpeaking));
    assert!(app.voice.is_listening(), "{:?}", app.voice.phase);
    ended(&mut app, 2, StreamOutcome::Done);
    assert!(app.voice.is_listening());
    // Nothing to say (all code): it listens at once.
    asked(&mut app, 3, true);
    delta(&mut app, 3, "```\nx = 1\n```");
    ended(&mut app, 3, StreamOutcome::Done);
    assert!(matches!(app.voice.phase, VoicePhase::Listening { .. }));
    // Off, it stays off.
    app.voice.forget_last_press();
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    asked(&mut app, 4, true);
    delta(&mut app, 4, "The total adds every price.");
    ended(&mut app, 4, StreamOutcome::Done);
    all_played(&mut app, &output);
    assert_eq!(app.voice.phase, VoicePhase::Idle);
}

/// A microphone that hears nothing.
struct Quiet;

impl crate::app::voice::Listening for Quiet {
    fn level(&self) -> f32 {
        0.0
    }
    fn silence_after_speech(&self) -> Option<f32> {
        None
    }
    fn speech_over(&self) -> Option<f32> {
        None
    }
    fn recent(&self, _seconds: f32) -> (Vec<f32>, u32) {
        (Vec::new(), 16_000)
    }
    fn full(&self) -> bool {
        false
    }
    fn error(&self) -> Option<String> {
        None
    }
    fn take(&mut self) -> clew_voice::capture::Recording {
        clew_voice::capture::Recording {
            samples: Vec::new(),
            rate: 16_000,
        }
    }
    fn stop(self: Box<Self>) -> clew_voice::capture::Recording {
        clew_voice::capture::Recording {
            samples: Vec::new(),
            rate: 16_000,
        }
    }
}

/// A sentence that cannot be said is passed over; a voice that cannot
/// speak at all — not installed, ended — stops speaking and says why; so
/// does an output that cannot open, or goes away.
#[test]
fn what_cannot_be_said_says_why() {
    let (mut app, voice, output) = speech_app("speech-fails");
    *voice.fail.lock().unwrap() = Some(SayError::Sentence(
        "no audio could be made from the text".into(),
    ));
    asked(&mut app, 1, true);
    delta(&mut app, 1, "This is. That is. Third");
    ended(&mut app, 1, StreamOutcome::Done);
    assert_eq!(voice.texts(), ["That is.", "Third"], "the next was said");
    all_played(&mut app, &output);
    *voice.fail.lock().unwrap() = Some(SayError::Voice(
        "clew-speak, which reads answers aloud, is not installed next to Clew".into(),
    ));
    asked(&mut app, 2, true);
    delta(&mut app, 2, "This is. That is. Third");
    ended(&mut app, 2, StreamOutcome::Done);
    assert!(!app.voice.speech.is_speaking());
    assert!(
        app.status.starts_with("Could not speak: clew-speak"),
        "{}",
        app.status
    );
    assert_eq!(voice.texts().len(), 2, "nothing more was asked of it");
    // No output.
    output.lock().unwrap().absent = true;
    asked(&mut app, 3, true);
    delta(&mut app, 3, "This is. Second");
    assert!(
        app.status.contains("no speaker or headphones"),
        "{}",
        app.status
    );
    assert!(!app.voice.speech.is_speaking());
    // A failure it plays through is no stop.
    output.lock().unwrap().absent = false;
    output.lock().unwrap().rest.clear();
    asked(&mut app, 4, true);
    delta(&mut app, 4, "This is. Second");
    output.lock().unwrap().error = Some("the speaker failed: an underrun".into());
    let tick = |app: &mut App| {
        let task = app.update(Message::Voice(VoiceMsg::SpeakTick));
        settle(app, task);
    };
    for _ in 0..4 {
        output.lock().unwrap().progress += 100;
        tick(&mut app);
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    assert!(app.voice.speech.is_speaking(), "{}", app.status);
    // One that plays no more is opened again, with what it had left …
    let opened = output.lock().unwrap().opened;
    tick(&mut app);
    std::thread::sleep(std::time::Duration::from_millis(80));
    tick(&mut app);
    assert!(app.voice.speech.is_speaking(), "{}", app.status);
    assert_eq!(output.lock().unwrap().opened, opened + 1, "opened again");
    assert_eq!(
        output.lock().unwrap().played.last(),
        Some(&200),
        "with the rest of what it had"
    );
    // … and when that one plays nothing either, Clew stops, saying why.
    tick(&mut app);
    std::thread::sleep(std::time::Duration::from_millis(80));
    tick(&mut app);
    assert!(!app.voice.speech.is_speaking());
    assert!(app.status.contains("an underrun"), "{}", app.status);
    // One that plays nothing, and says nothing, is taken for stopped too.
    output.lock().unwrap().error = None;
    asked(&mut app, 5, true);
    delta(&mut app, 5, "This is. Second");
    for _ in 0..2 {
        tick(&mut app);
        std::thread::sleep(std::time::Duration::from_millis(350));
        tick(&mut app);
    }
    assert!(!app.voice.speech.is_speaking());
    assert!(
        app.status.contains("the speaker stopped playing"),
        "{}",
        app.status
    );
    // The voice failing is said on the Ask card too, until what is said
    // next is heard.
    let (mut app, voice, _) = speech_app("speech-failed-said");
    *voice.fail.lock().unwrap() = Some(SayError::Voice("the voice ended unexpectedly".into()));
    asked(&mut app, 1, true);
    delta(&mut app, 1, "This is. Second");
    assert!(
        matches!(
            &app.voice.speech.blocked,
            Some(Blocked::Failed { why, stream: 1 }) if why.contains("ended unexpectedly")
        ),
        "{:?}",
        app.voice.speech.blocked
    );
    asked(&mut app, 2, true);
    delta(&mut app, 2, "This is. Second");
    assert_eq!(app.voice.speech.blocked, None, "heard again");
    // Without the voice downloaded: nothing said, and where to get it — on
    // the status line, and on the Ask card until it is put away.
    let (mut app, voice, _) = speech_app("speech-none");
    let store = app.voice.store.clone().unwrap();
    speech::remove(&store, speech::find("supertonic-3").unwrap()).unwrap();
    asked(&mut app, 1, true);
    delta(&mut app, 1, "This is. Second");
    assert!(voice.texts().is_empty());
    assert!(app.status.contains("Supertonic 3"), "{}", app.status);
    assert!(!app.voice.speech.is_speaking());
    let missing = |stream| {
        Some(Blocked::Missing {
            model: "supertonic-3",
            lang: "en",
            stream,
        })
    };
    assert_eq!(app.voice.speech.blocked, missing(1));
    // Reading aloud turned off: nothing is said to be missing.
    let _ = app.update(Message::Voice(VoiceMsg::SetSpeak(ReadAloud::Never)));
    assert_eq!(app.voice.speech.blocked, None);
    let _ = app.update(Message::Voice(VoiceMsg::SetSpeak(ReadAloud::Spoken)));
    asked(&mut app, 2, true);
    delta(&mut app, 2, "This is. Second");
    assert_eq!(
        app.voice.speech.blocked,
        missing(2),
        "said again of this one"
    );
    // Put away, it is not said again in this window: a reader who does not
    // want the voice is not asked at every answer.
    // The ✕ of a notice said over since puts nothing away unseen.
    let _ = app.update(Message::Voice(VoiceMsg::DismissBlocked(
        missing(1).unwrap(),
    )));
    assert_eq!(app.voice.speech.blocked, missing(2));
    let _ = app.update(Message::Voice(VoiceMsg::DismissBlocked(
        missing(2).unwrap(),
    )));
    assert_eq!(app.voice.speech.blocked, None);
    asked(&mut app, 3, true);
    delta(&mut app, 3, "This is. Second");
    assert_eq!(app.voice.speech.blocked, None, "put away for the window");
    // Downloaded — and since let go of — it may be said of again.
    let _ = app.update(Message::Voice(VoiceMsg::DownloadSpeech("supertonic-3")));
    let _ = app.update(Message::Voice(VoiceMsg::SpeechDownloaded {
        id: "supertonic-3",
        result: Ok(()),
    }));
    asked(&mut app, 4, true);
    delta(&mut app, 4, "This is. Second");
    assert_eq!(app.voice.speech.blocked, missing(4));
    // Downloaded and here: nothing keeps English answers from being heard.
    let _ = app.update(Message::Voice(VoiceMsg::DownloadSpeech("supertonic-3")));
    install(&app, speech::find("supertonic-3").unwrap());
    let _ = app.update(Message::Voice(VoiceMsg::SpeechDownloaded {
        id: "supertonic-3",
        result: Ok(()),
    }));
    assert_eq!(app.voice.speech.blocked, None);
}

/// A voice missing is said of the answer it kept from being heard, while
/// that answer is the last and one read aloud: not of the next until it
/// too is not heard — it may be — nor over a typed one Clew does not read,
/// nor once typed ones are no longer read, nor in a new session, nor on the
/// status line as though no answer were heard. Stopped, that answer was
/// still not heard: it is still said.
#[test]
fn a_voice_missing_is_said_of_its_answer() {
    let (mut app, _voice, _) = speech_app("speech-missing-of-answer");
    let store = app.voice.store.clone().unwrap();
    speech::remove(&store, speech::find("kokoro-v1.1-zh").unwrap()).unwrap();
    install(&app, speech::find("supertonic-3").unwrap());
    let shown = |app: &App| match app.blocked_now() {
        Some((Blocked::Missing { stream, .. }, true)) => Some(*stream),
        _ => None,
    };
    asked(&mut app, 1, true);
    delta(&mut app, 1, "总数是所有价格的和。然后");
    assert_eq!(shown(&app), Some(1));
    assert_eq!(
        app.status, "Kokoro Chinese is needed to read this answer aloud",
        "not that no answer is heard: English ones are"
    );
    // Asked again by voice: not said of the new answer, which may be heard …
    ended(&mut app, 1, StreamOutcome::Done);
    asked(&mut app, 2, true);
    delta(&mut app, 2, "总数");
    assert_eq!(shown(&app), None, "not said of an answer not yet heard");
    // … and said of it once its first sentence is not.
    delta(&mut app, 2, "是所有价格的和。然后");
    assert_eq!(shown(&app), Some(2));
    // A typed question's answer, not read aloud: nothing said over it.
    ended(&mut app, 2, StreamOutcome::Done);
    asked(&mut app, 3, false);
    delta(&mut app, 3, "The total adds every price. Then");
    assert_eq!(shown(&app), None);
    // Stopped, the answer it is said of was still not heard.
    asked(&mut app, 4, true);
    delta(&mut app, 4, "总数是所有价格的和。然后");
    assert_eq!(shown(&app), Some(4));
    let _ = app.update(Message::Voice(VoiceMsg::StopSpeaking));
    assert_eq!(shown(&app), Some(4), "still so, stopped");
    // The next stopped before its first word: nothing of it read, and what
    // is said of the last is not said of it.
    asked(&mut app, 5, true);
    let _ = app.update(Message::Voice(VoiceMsg::StopSpeaking));
    delta(&mut app, 5, "The total adds every price. Then");
    assert!(
        matches!(
            app.voice.speech.blocked,
            Some(Blocked::Missing { stream: 4, .. })
        ),
        "{:?}",
        app.voice.speech.blocked
    );
    assert_eq!(shown(&app), None, "not of this answer");
    // Not in a new session.
    asked(&mut app, 6, true);
    delta(&mut app, 6, "总数是所有价格的和。然后");
    assert_eq!(shown(&app), Some(6));
    // Got in another window: there is no Download to offer.
    let kokoro = speech::find("kokoro-v1.1-zh").unwrap();
    let Ok(claim) = Claim::take(speech::dir(&store, kokoro), ClaimedFor::Download) else {
        panic!("the voice's folder claimed");
    };
    assert_eq!(shown(&app), None, "got in another window");
    drop(claim);
    assert_eq!(shown(&app), Some(6));
    let _ = app.update(Message::Ask(AskMsg::NewSession));
    assert_eq!(shown(&app), None, "a new session");
    // Every answer read: a typed one's said of; no longer, and it is not.
    let _ = app.update(Message::Voice(VoiceMsg::SetSpeak(ReadAloud::Always)));
    asked(&mut app, 7, false);
    delta(&mut app, 7, "总数是所有价格的和。然后");
    assert_eq!(shown(&app), Some(7));
    let _ = app.update(Message::Voice(VoiceMsg::SetSpeak(ReadAloud::Spoken)));
    assert_eq!(shown(&app), None, "typed answers no longer read");
}

/// The voice failing partway through an answer is said of that answer —
/// on its card, which is not opened for it: put away, it stays away —
/// while it is the last and one read aloud: not over a typed one Clew does
/// not read, nor in a new session.
#[test]
fn a_voice_failing_is_said_of_its_answer() {
    let (mut app, voice, _) = speech_app("speech-failed-of-answer");
    let shown = |app: &App| match app.blocked_now() {
        Some((Blocked::Failed { stream, .. }, _)) => Some(*stream),
        _ => None,
    };
    assert!(!app.ask_view.is_open());
    *voice.fail.lock().unwrap() = Some(SayError::Voice("the voice ended unexpectedly".into()));
    asked(&mut app, 1, true);
    delta(&mut app, 1, "This is. Second");
    assert_eq!(shown(&app), Some(1));
    assert!(
        !app.ask_view.is_open(),
        "the card opened by a voice failing"
    );
    // A typed question's answer, not read aloud: nothing said over it.
    ended(&mut app, 1, StreamOutcome::Done);
    asked(&mut app, 2, false);
    delta(&mut app, 2, "This is. Second");
    assert_eq!(shown(&app), None);
    // Not in a new session.
    *voice.fail.lock().unwrap() = Some(SayError::Voice("the voice ended unexpectedly".into()));
    asked(&mut app, 3, true);
    delta(&mut app, 3, "This is. Second");
    assert_eq!(shown(&app), Some(3));
    let _ = app.update(Message::Ask(AskMsg::NewSession));
    assert_eq!(shown(&app), None, "a new session");
}

/// An answer the Ask card said needs a voice is read once that voice is
/// downloaded — what its Download was pressed for — while it is still the
/// last answer — its card away, as an answer leaves it; not once another
/// has been asked, nor once the reader closed its card, nor over what Clew
/// is saying, nor once the reader stopped it.
#[test]
fn an_answer_is_read_once_its_voice_comes() {
    let (mut app, voice, output) = speech_app("speech-read-once-here");
    let store = app.voice.store.clone().unwrap();
    let english = speech::find("supertonic-3").unwrap();
    let unheard = |app: &mut App, stream| {
        speech::remove(&store, english).unwrap();
        asked(app, stream, true);
        delta(app, stream, "This is. Second");
        ended(app, stream, StreamOutcome::Done);
        assert!(
            matches!(app.voice.speech.blocked, Some(Blocked::Missing { stream: s, .. }) if s == stream),
            "{:?}",
            app.voice.speech.blocked
        );
    };
    let downloaded = |app: &mut App| {
        let _ = app.update(Message::Voice(VoiceMsg::DownloadSpeech("supertonic-3")));
        install(app, english);
        let task = app.update(Message::Voice(VoiceMsg::SpeechDownloaded {
            id: "supertonic-3",
            result: Ok(()),
        }));
        settle(app, task);
    };
    unheard(&mut app, 1);
    assert!(!app.ask_view.is_open(), "the card opened by an answer");
    assert!(voice.texts().is_empty());
    downloaded(&mut app);
    assert_eq!(app.voice.speech.blocked, None);
    assert_eq!(voice.texts(), ["This is.", "Second"], "read now");
    // Another asked since: that one is not read over it.
    let _ = app.update(Message::Voice(VoiceMsg::StopSpeaking));
    let said = voice.texts().len();
    unheard(&mut app, 2);
    asked(&mut app, 3, false);
    downloaded(&mut app);
    assert_eq!(voice.texts().len(), said, "not the last answer");
    // The card opened on it and closed: nothing read out of nowhere.
    unheard(&mut app, 4);
    app.reveal_ask();
    app.hide_ask();
    downloaded(&mut app);
    assert_eq!(voice.texts().len(), said, "the card closed");
    // Clew saying something else: not said over it.
    unheard(&mut app, 5);
    app.voice
        .speech
        .speak_for_test(Box::new(Output(output.clone())), 0.3);
    downloaded(&mut app);
    assert_eq!(voice.texts().len(), said, "said over Clew");
    app.stop_speaking();
    // Stopped by the reader as it came: not read after all.
    speech::remove(&store, english).unwrap();
    asked(&mut app, 6, true);
    delta(&mut app, 6, "This is. Second");
    let _ = app.update(Message::Voice(VoiceMsg::StopSpeaking));
    ended(&mut app, 6, StreamOutcome::Done);
    assert!(
        matches!(
            app.voice.speech.blocked,
            Some(Blocked::Missing { stream: 6, .. })
        ),
        "{:?}",
        app.voice.speech.blocked
    );
    downloaded(&mut app);
    assert_eq!(voice.texts().len(), said, "stopped");
}

/// An answer read in part — its English by Supertonic, its Chinese, which
/// only Kokoro Chinese speaks, not — is read on from what went unsaid once
/// Kokoro Chinese is downloaded: not again from its start.
#[test]
fn only_what_went_unsaid_is_read_once_its_voice_comes() {
    let (mut app, voice, output) = speech_app("speech-read-unsaid");
    let store = app.voice.store.clone().unwrap();
    let kokoro = speech::find("kokoro-v1.1-zh").unwrap();
    speech::remove(&store, kokoro).unwrap();
    install(&app, speech::find("supertonic-3").unwrap());
    asked(&mut app, 1, true);
    delta(
        &mut app,
        1,
        "The total adds every price. 总数是所有价格的和。",
    );
    ended(&mut app, 1, StreamOutcome::Done);
    all_played(&mut app, &output);
    assert_eq!(voice.texts(), ["The total adds every price."]);
    assert!(
        matches!(
            app.voice.speech.blocked,
            Some(Blocked::Missing { stream: 1, .. })
        ),
        "{:?}",
        app.voice.speech.blocked
    );
    let _ = app.update(Message::Voice(VoiceMsg::DownloadSpeech("kokoro-v1.1-zh")));
    install(&app, kokoro);
    let task = app.update(Message::Voice(VoiceMsg::SpeechDownloaded {
        id: "kokoro-v1.1-zh",
        result: Ok(()),
    }));
    settle(&mut app, task);
    assert_eq!(
        voice.texts(),
        ["The total adds every price.", "总数是所有价格的和。"],
        "the Chinese alone, read now"
    );
}

/// Its voice downloaded while Clew still says what it could of the
/// answer, what went unsaid is said after that — not lost; and of an
/// answer the reader stopped, nothing is said once its voice comes.
#[test]
fn what_went_unsaid_waits_for_what_is_being_said() {
    let (mut app, voice, output) = speech_app("speech-unsaid-speaking");
    let store = app.voice.store.clone().unwrap();
    let kokoro = speech::find("kokoro-v1.1-zh").unwrap();
    let unsaid = |app: &mut App, stream| {
        speech::remove(&store, kokoro).unwrap();
        asked(app, stream, true);
        delta(
            app,
            stream,
            "总数是所有价格的和。The total adds every price. Then it rounds.",
        );
        ended(app, stream, StreamOutcome::Done);
        assert!(app.voice.speech.is_speaking());
    };
    let downloaded = |app: &mut App| {
        let _ = app.update(Message::Voice(VoiceMsg::DownloadSpeech("kokoro-v1.1-zh")));
        install(app, kokoro);
        let task = app.update(Message::Voice(VoiceMsg::SpeechDownloaded {
            id: "kokoro-v1.1-zh",
            result: Ok(()),
        }));
        settle(app, task);
    };
    install(&app, speech::find("supertonic-3").unwrap());
    unsaid(&mut app, 1);
    downloaded(&mut app);
    all_played(&mut app, &output);
    all_played(&mut app, &output);
    assert_eq!(
        voice.texts(),
        [
            "The total adds every price.",
            "Then it rounds.",
            "总数是所有价格的和。"
        ]
    );
    // Settings' Try, nothing being said: what went unsaid stays, and is
    // read once its voice comes.
    let said = voice.texts().len();
    unsaid(&mut app, 3);
    for _ in 0..5 {
        if app.voice.speech.is_speaking() {
            all_played(&mut app, &output);
        }
    }
    assert!(!app.voice.speech.is_speaking(), "all said that could be");
    let task = app.update(Message::Voice(VoiceMsg::TrySpeech("supertonic-3")));
    settle(&mut app, task);
    for _ in 0..5 {
        if app.voice.speech.is_speaking() {
            all_played(&mut app, &output);
        }
    }
    downloaded(&mut app);
    all_played(&mut app, &output);
    assert_eq!(
        voice.texts()[said..].last().map(String::as_str),
        Some("总数是所有价格的和。"),
        "{:?}",
        voice.texts()
    );
    // Stopped by the reader as its last sentences were said: what went
    // unsaid of it is not said either.
    let before = voice.texts().len();
    unsaid(&mut app, 2);
    let _ = app.update(Message::Voice(VoiceMsg::StopSpeaking));
    downloaded(&mut app);
    all_played(&mut app, &output);
    assert!(
        !voice.texts()[before..].contains(&"总数是所有价格的和。".to_string()),
        "{:?}",
        voice.texts()
    );
}

/// What went unsaid of an answer, its voice come while Clew is still
/// reading it, is said next — in its place, before what of the answer
/// waits to be said.
#[test]
fn what_went_unsaid_is_said_in_its_place() {
    let (mut app, voice, output) = speech_app("speech-unsaid-place");
    let store = app.voice.store.clone().unwrap();
    let kokoro = speech::find("kokoro-v1.1-zh").unwrap();
    speech::remove(&store, kokoro).unwrap();
    install(&app, speech::find("supertonic-3").unwrap());
    // Plenty yet to play: the next sentence waits to be made.
    output.lock().unwrap().queued = 60.0;
    asked(&mut app, 1, true);
    delta(
        &mut app,
        1,
        "总数是所有价格的和。The total adds every price. Then it rounds.",
    );
    ended(&mut app, 1, StreamOutcome::Done);
    assert_eq!(voice.texts(), ["The total adds every price."]);
    let _ = app.update(Message::Voice(VoiceMsg::DownloadSpeech("kokoro-v1.1-zh")));
    install(&app, kokoro);
    let task = app.update(Message::Voice(VoiceMsg::SpeechDownloaded {
        id: "kokoro-v1.1-zh",
        result: Ok(()),
    }));
    settle(&mut app, task);
    output.lock().unwrap().queued = 0.0;
    for _ in 0..4 {
        all_played(&mut app, &output);
    }
    assert_eq!(
        voice.texts(),
        [
            "The total adds every price.",
            "总数是所有价格的和。",
            "Then it rounds."
        ]
    );
}

/// Its voice come while Settings' Try speaks, or while someone is heard
/// saying something with Clew silent, what went unsaid waits — and is
/// said once Try is over, or they are heard out.
#[test]
fn what_went_unsaid_waits_for_clew_to_be_free_to_say_it() {
    // Try speaking; Try stopped by the reader; someone heard; the voice
    // key pressed over Try, or words to Clew said over it — the reader
    // taking the floor, which lets go of it.
    for case in ["tried", "stopped", "heard", "keyed", "talked"] {
        let (mut app, voice, output) = speech_app("speech-unsaid-put-off");
        let model = app.voice.prefs.model();
        let store = app.voice.store.clone().unwrap();
        std::fs::create_dir_all(store.dir()).unwrap();
        std::fs::write(store.path(model), b"a model").unwrap();
        let kokoro = speech::find("kokoro-v1.1-zh").unwrap();
        speech::remove(&store, kokoro).unwrap();
        install(&app, speech::find("supertonic-3").unwrap());
        app.voice.open_mic = talking_mic;
        app.voice.transcriber = Arc::new(Hears("wait".into()));
        TALK.with(|t| t.set(None));
        OVER.with(|o| o.set(None));
        GONE.with(|g| g.set(false));
        let _ = app.update(Message::Voice(VoiceMsg::Toggle));
        keep_listening(&mut app);
        asked(&mut app, 1, true);
        delta(&mut app, 1, "总数是所有价格的和。");
        ended(&mut app, 1, StreamOutcome::Done);
        assert!(voice.texts().is_empty());
        if case == "heard" {
            TALK.with(|t| t.set(Some(0.1)));
        } else {
            let task = app.update(Message::Voice(VoiceMsg::TrySpeech("supertonic-3")));
            settle(&mut app, task);
        }
        let _ = app.update(Message::Voice(VoiceMsg::DownloadSpeech("kokoro-v1.1-zh")));
        install(&app, kokoro);
        let task = app.update(Message::Voice(VoiceMsg::SpeechDownloaded {
            id: "kokoro-v1.1-zh",
            result: Ok(()),
        }));
        settle(&mut app, task);
        let chinese = |voice: &Voice| voice.texts().contains(&"总数是所有价格的和。".to_string());
        assert!(
            !chinese(&voice),
            "{case}: not over Try, nor over the reader"
        );
        assert!(app.voice.speech.has_put_off(), "{case}: put off");
        match case {
            "tried" => {
                for _ in 0..4 {
                    if app.voice.speech.is_speaking() {
                        all_played(&mut app, &output);
                    }
                }
            }
            "stopped" => {
                // Stopping Try stops nothing of the answer.
                let _ = app.update(Message::Voice(VoiceMsg::StopSpeaking));
                let task = app.update(Message::Voice(VoiceMsg::Tick));
                settle(&mut app, task);
            }
            "keyed" => {
                app.voice.forget_last_press();
                let task = app.update(Message::Voice(VoiceMsg::Toggle));
                keep_listening(&mut app);
                settle(&mut app, task);
                let task = app.update(Message::Voice(VoiceMsg::Tick));
                settle(&mut app, task);
                assert!(!chinese(&voice), "the reader has the floor");
                assert!(!app.voice.speech.has_put_off());
                assert!(app.voice.mic_on);
                continue;
            }
            "talked" => {
                talk(Some(0.1));
                voice_tick(&mut app);
                assert!(app.voice.speech.held(), "Try held for the words");
                TALK.with(|t| t.set(Some(crate::app::voice::END_SILENCE + 0.1)));
                let task = app.update(Message::Voice(VoiceMsg::Tick));
                TALK.with(|t| t.set(None));
                settle(&mut app, task);
                let task = app.update(Message::Voice(VoiceMsg::Tick));
                settle(&mut app, task);
                assert!(!app.voice.speech.trying(), "Try stopped");
                assert!(!chinese(&voice), "the reader has the floor");
                assert!(!app.voice.speech.has_put_off());
                assert!(app.voice.mic_on);
                continue;
            }
            _ => {
                TALK.with(|t| t.set(None));
                let task = app.update(Message::Voice(VoiceMsg::Tick));
                settle(&mut app, task);
            }
        }
        assert!(
            chinese(&voice),
            "{case}: said once Clew may {:?}",
            voice.texts()
        );
        assert!(!app.voice.speech.has_put_off());
        let _ = app.update(Message::Voice(VoiceMsg::Toggle));
        keep_listening(&mut app);
    }
}

/// A voice downloaded says which answers it reads — none of those in the
/// language spoken, when it does not speak it: Supertonic 3, to a reader
/// who speaks Chinese, is only ready.
#[test]
fn a_voice_downloaded_says_what_it_reads() {
    let (mut app, _voice, _) = speech_app("speech-ready-says");
    let supertonic = speech::find("supertonic-3").unwrap();
    let store = app.voice.store.clone().unwrap();
    let downloaded = |app: &mut App, language: &str| {
        app.voice.prefs.language = Some(language.into());
        let _ = speech::remove(&store, supertonic);
        let _ = app.update(Message::Voice(VoiceMsg::DownloadSpeech("supertonic-3")));
        install(app, supertonic);
        let task = app.update(Message::Voice(VoiceMsg::SpeechDownloaded {
            id: "supertonic-3",
            result: Ok(()),
        }));
        settle(app, task);
        app.status.clone()
    };
    assert_eq!(
        downloaded(&mut app, "en"),
        "Supertonic 3 is ready. Answers to questions you ask by voice are read aloud."
    );
    assert_eq!(downloaded(&mut app, "zh"), "Supertonic 3 is ready");
}

/// Held before anything plays — called as an answer is on its way: what
/// comes opens held, and plays once Clew goes on.
#[test]
fn what_comes_while_clew_is_held_waits() {
    let (mut app, _, output) = speech_app("speech-held-first");
    asked(&mut app, 1, true);
    app.voice.speech.hold();
    assert!(app.voice.speech.held() && !app.voice.speech.is_speaking());
    delta(&mut app, 1, "The total adds every price. Then");
    assert_eq!(output.lock().unwrap().opened, 1);
    assert!(output.lock().unwrap().paused, "opened held");
    app.voice.speech.go_on();
    assert!(!output.lock().unwrap().paused);
}

/// The Ask card speaks of answers only: Settings' Try failing is said on
/// the status line, where Try was pressed, not on the card; and reading
/// aloud turned off in another window puts the card's notice away in this
/// one too.
#[test]
fn the_ask_card_speaks_only_of_answers() {
    let (mut app, voice, _) = speech_app("speech-try-fails");
    let ended = || SayError::Voice("the voice ended unexpectedly".into());
    *voice.fail.lock().unwrap() = Some(ended());
    let task = app.update(Message::Voice(VoiceMsg::TrySpeech("supertonic-3")));
    settle(&mut app, task);
    assert!(app.status.contains("ended unexpectedly"), "{}", app.status);
    assert_eq!(app.voice.speech.blocked, None);
    *voice.fail.lock().unwrap() = Some(ended());
    asked(&mut app, 1, true);
    delta(&mut app, 1, "This is. Second");
    assert!(
        matches!(app.voice.speech.blocked, Some(Blocked::Failed { .. })),
        "{:?}",
        app.voice.speech.blocked
    );
    // Try heard — perhaps another voice — does not say the answer's works.
    let task = app.update(Message::Voice(VoiceMsg::TrySpeech("supertonic-3")));
    settle(&mut app, task);
    assert!(
        matches!(app.voice.speech.blocked, Some(Blocked::Failed { .. })),
        "{:?}",
        app.voice.speech.blocked
    );
    // An answer asked while Try is heard stops it, and is an answer: its
    // voice failing is said on the card.
    assert!(app.voice.speech.is_speaking(), "Try still heard");
    *voice.fail.lock().unwrap() = Some(ended());
    asked(&mut app, 2, true);
    delta(&mut app, 2, "This is. Second");
    assert!(
        matches!(
            app.voice.speech.blocked,
            Some(Blocked::Failed { stream: 2, .. })
        ),
        "{:?}",
        app.voice.speech.blocked
    );
    let mut prefs = app.voice.prefs.clone();
    prefs.read_aloud = ReadAloud::Never;
    app.adopt_voice_prefs(prefs);
    assert_eq!(app.voice.speech.blocked, None);
}

/// Asked by voice while the voice that would read the answer downloads in
/// this window, the Ask card says so, with how far it has come — not
/// nothing; and the download finished, the notice goes.
#[test]
fn an_answer_heard_while_its_voice_downloads_says_so() {
    let (mut app, voice, _) = speech_app("speech-while-downloading");
    let store = app.voice.store.clone().unwrap();
    speech::remove(&store, speech::find("supertonic-3").unwrap()).unwrap();
    let _ = app.update(Message::Voice(VoiceMsg::DownloadSpeech("supertonic-3")));
    assert!(app.voice.speech.downloads.contains_key("supertonic-3"));
    asked(&mut app, 1, true);
    delta(&mut app, 1, "This is. Second");
    assert!(voice.texts().is_empty());
    assert_eq!(
        app.voice.speech.blocked,
        Some(Blocked::Missing {
            model: "supertonic-3",
            lang: "en",
            stream: 1,
        })
    );
    assert!(
        app.blocked_now().is_some(),
        "said, with how far it has come"
    );
    install(&app, speech::find("supertonic-3").unwrap());
    let task = app.update(Message::Voice(VoiceMsg::SpeechDownloaded {
        id: "supertonic-3",
        result: Ok(()),
    }));
    settle(&mut app, task);
    assert_eq!(app.voice.speech.blocked, None);
    // What went unsaid of it is read now, the rest still coming.
    assert_eq!(voice.texts(), ["This is."]);
}

/// A reader with Supertonic alone hears their answers in English: each
/// sentence is read by the voice here that speaks its language. Chinese,
/// which only Kokoro Chinese speaks, is not heard, and Kokoro Chinese is
/// what is said to get; once it is here, it reads the Chinese, and
/// Supertonic the English still.
#[test]
fn the_best_voice_here_reads_each_sentence() {
    let (mut app, voice, _) = speech_app("speech-best-here");
    let store = app.voice.store.clone().unwrap();
    speech::remove(&store, speech::find("kokoro-v1.1-zh").unwrap()).unwrap();
    asked(&mut app, 1, true);
    delta(&mut app, 1, "The total adds every price. Then");
    let said = voice.said.lock().unwrap().clone();
    assert_eq!(
        said.iter()
            .map(|s| (s.model, s.lang.as_str()))
            .collect::<Vec<_>>(),
        [("supertonic-3", "en")]
    );
    assert_eq!(app.voice.speech.blocked, None);
    ended(&mut app, 1, StreamOutcome::Done);
    let said = voice.said.lock().unwrap().len();
    // Chinese: no voice here speaks it.
    let _ = app.update(Message::Voice(VoiceMsg::StopSpeaking));
    asked(&mut app, 2, true);
    delta(&mut app, 2, "总数是所有价格的和。然后");
    assert_eq!(voice.said.lock().unwrap().len(), said, "nothing more said");
    assert_eq!(
        app.voice.speech.blocked,
        Some(Blocked::Missing {
            model: "kokoro-v1.1-zh",
            lang: "zh",
            stream: 2,
        })
    );
    // An answer in English after it is heard, and what kept the Chinese one
    // from being heard is not said of it.
    ended(&mut app, 2, StreamOutcome::Done);
    asked(&mut app, 3, true);
    delta(&mut app, 3, "The total adds every price. Then");
    let said = voice.said.lock().unwrap().last().cloned().unwrap();
    assert_eq!((said.model, said.lang.as_str()), ("supertonic-3", "en"));
    assert_eq!(app.voice.speech.blocked, None);
    // Kokoro Chinese here: it reads Chinese; English is still Supertonic's.
    let _ = app.update(Message::Voice(VoiceMsg::StopSpeaking));
    install(&app, speech::find("kokoro-v1.1-zh").unwrap());
    asked(&mut app, 4, true);
    delta(
        &mut app,
        4,
        "总数是所有价格的和。The total adds every price. Then",
    );
    let said = voice.said.lock().unwrap().clone();
    let said: Vec<_> = said[said.len() - 2..]
        .iter()
        .map(|s| (s.model, s.lang.as_str()))
        .collect();
    assert_eq!(said, [("kokoro-v1.1-zh", "zh"), ("supertonic-3", "en")]);
}

/// Try says a sentence in the interface's language with the model asked
/// for; picking a voice says it in that voice. A voice that does not speak
/// the interface's language says it in English — or, Kokoro Chinese, which
/// speaks Chinese alone, in Chinese.
#[test]
fn try_says_a_sample_in_the_readers_language() {
    use crate::i18n::{Lang, with_lang};
    let (mut app, voice, output) = speech_app("speech-try");
    let task = app.update(Message::Voice(VoiceMsg::TrySpeech("supertonic-3")));
    settle(&mut app, task);
    let said = voice.said.lock().unwrap().last().cloned().unwrap();
    assert_eq!(said.lang, "en");
    assert!(said.text.contains("Clew"), "{}", said.text);
    // Tried, until all is said.
    assert!(app.voice.speech.trying());
    all_played(&mut app, &output);
    assert!(!app.voice.speech.trying());
    with_lang(Lang::Fr, || {
        let task = app.update(Message::Voice(VoiceMsg::PickSpeechVoice {
            model: "supertonic-3",
            voice: 7,
        }));
        settle(&mut app, task);
    });
    let said = voice.said.lock().unwrap().last().cloned().unwrap();
    assert_eq!((said.lang.as_str(), said.voice), ("fr", 7));
    assert_ne!(
        said.text,
        "This is how Clew sounds when it reads an answer aloud."
    );
    // In Chinese, Kokoro Chinese says it in Chinese; Supertonic, which does
    // not speak Chinese, in English.
    let chinese = with_lang(Lang::Zh, || {
        let task = app.update(Message::Voice(VoiceMsg::TrySpeech("kokoro-v1.1-zh")));
        settle(&mut app, task);
        let said = voice.said.lock().unwrap().last().cloned().unwrap();
        assert_eq!((said.model, said.lang.as_str()), ("kokoro-v1.1-zh", "zh"));
        let task = app.update(Message::Voice(VoiceMsg::TrySpeech("supertonic-3")));
        settle(&mut app, task);
        let english = voice.said.lock().unwrap().last().cloned().unwrap();
        assert_eq!(
            (english.model, english.lang.as_str()),
            ("supertonic-3", "en")
        );
        said.text
    });
    // In English too, Kokoro Chinese says it in Chinese: it speaks no other.
    let task = app.update(Message::Voice(VoiceMsg::TrySpeech("kokoro-v1.1-zh")));
    settle(&mut app, task);
    let said = voice.said.lock().unwrap().last().cloned().unwrap();
    assert_eq!(
        (said.lang.as_str(), said.text.as_str()),
        ("zh", chinese.as_str())
    );
    // In Korean, Supertonic says it in Korean.
    with_lang(Lang::Ko, || {
        let task = app.update(Message::Voice(VoiceMsg::TrySpeech("supertonic-3")));
        settle(&mut app, task);
        let said = voice.said.lock().unwrap().last().cloned().unwrap();
        assert_eq!((said.model, said.lang.as_str()), ("supertonic-3", "ko"));
    });
    // A voice the model does not have is not taken.
    let before = app.voice.prefs.voices.clone();
    let _ = app.update(Message::Voice(VoiceMsg::PickSpeechVoice {
        model: "supertonic-3",
        voice: 99,
    }));
    let _ = app.update(Message::Voice(VoiceMsg::PickSpeechVoice {
        model: "kokoro-v1.1-zh",
        voice: 0,
    }));
    assert_eq!(app.voice.prefs.voices, before);
}

/// The speech settings are kept in config.toml, and read back; what is
/// not one of the choices is not taken.
#[test]
fn speech_settings_are_kept() {
    let data = test_dir("speech-prefs-data");
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&data).unwrap();
    let _env = data_dir_override(&data);
    let (mut app, _, _) = speech_app("speech-prefs");
    let _ = app.update(Message::Voice(VoiceMsg::SetSpeak(ReadAloud::Never)));
    let _ = app.update(Message::Voice(VoiceMsg::SetSpeed(1.25)));
    let task = app.update(Message::Voice(VoiceMsg::PickSpeechVoice {
        model: "supertonic-3",
        voice: 5,
    }));
    settle(&mut app, task);
    let read = VoicePrefs::load();
    assert_eq!(read, app.voice.prefs);
    assert_eq!(read.read_aloud, ReadAloud::Never);
    assert_eq!(read.speed, 1.25);
    assert_eq!(read.voice_for(speech::find("supertonic-3").unwrap()), 5);
    let kokoro = speech::find("kokoro-v1.1-zh").unwrap();
    assert_eq!(read.voice_for(kokoro), kokoro.default_voice);
    let _ = app.update(Message::Voice(VoiceMsg::SetSpeed(9.0)));
    assert_eq!(app.voice.prefs.speed, 1.25);
    // Kept as a switch by an earlier Clew: on read the answers to spoken
    // questions, off none; what is none of these is not taken.
    for (kept, read_aloud) in [
        (toml::Value::Boolean(true), ReadAloud::Spoken),
        (toml::Value::Boolean(false), ReadAloud::Never),
        (toml::Value::String("always".into()), ReadAloud::Always),
        (toml::Value::String("loudly".into()), ReadAloud::Spoken),
    ] {
        clew_core::globalconfig::edit(|root| {
            if let Some(voice) = root.get_mut("voice").and_then(|v| v.as_table_mut()) {
                voice.insert("speak".into(), kept.clone());
            }
        })
        .unwrap();
        assert_eq!(VoicePrefs::load().read_aloud, read_aloud, "{kept}");
    }
}

/// Every file a fetch was asked for, and the most it might be.
static FETCHED: Mutex<Vec<(String, u64)>> = Mutex::new(Vec::new());

fn junk_fetch(
    url: &str,
    max_bytes: u64,
    _cancel: &AtomicBool,
    sink: &mut dyn std::io::Write,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<u64, String> {
    FETCHED.lock().unwrap().push((url.to_string(), max_bytes));
    std::thread::sleep(std::time::Duration::from_millis(200));
    sink.write_all(b"not the file").map_err(|e| e.to_string())?;
    progress(12, None);
    Ok(12)
}

/// A speech model is downloaded file by file — only those not here yet,
/// each from its pinned revision and capped at its published size — and
/// each is verified: one that is not as published is refused and leaves
/// nothing. Cancel stops it; Remove deletes it, the voice let go first.
#[test]
fn speech_models_download_verified_file_by_file() {
    let (mut app, voice, _) = speech_app("speech-download");
    let model = speech::find("supertonic-3").unwrap();
    let store = app.voice.store.clone().unwrap();
    // All but its last file are here.
    install(&app, model);
    let last = model.files.last().unwrap();
    std::fs::remove_file(speech::path(&store, model, last)).unwrap();
    assert!(!app.speech_installed(model));
    app.voice.fetch = junk_fetch;
    FETCHED.lock().unwrap().clear();
    let task = app.update(Message::Voice(VoiceMsg::DownloadSpeech("supertonic-3")));
    assert!(app.voice.speech.downloads.contains_key("supertonic-3"));
    // Twice is once.
    let again = app.update(Message::Voice(VoiceMsg::DownloadSpeech("supertonic-3")));
    settle(&mut app, again);
    settle(&mut app, task);
    assert_eq!(
        FETCHED.lock().unwrap().as_slice(),
        [(model.url(last), last.bytes)]
    );
    assert!(model.url(last).contains(model.revision));
    let error = app
        .voice
        .speech
        .download_errors
        .get("supertonic-3")
        .cloned()
        .unwrap();
    assert!(error.contains("does not match the published"), "{error}");
    assert!(!speech::path(&store, model, last).exists());
    let dir = speech::dir(&store, model);
    assert!(
        std::fs::read_dir(&dir).unwrap().all(|e| !e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .ends_with(".part")),
        "nothing half-written left"
    );
    // Cancelled: whatever it says after is nobody's.
    let task = app.update(Message::Voice(VoiceMsg::DownloadSpeech("supertonic-3")));
    let _ = app.update(Message::Voice(VoiceMsg::CancelSpeechDownload(
        "supertonic-3",
    )));
    assert!(app.voice.speech.downloads.is_empty());
    let before = app.status.clone();
    settle(&mut app, task);
    assert_eq!(app.status, before);
    // Removed: the voice let go of first.
    let task = app.update(Message::Voice(VoiceMsg::RemoveSpeech("supertonic-3")));
    settle(&mut app, task);
    assert!(!dir.exists());
    assert_eq!(*voice.stopped.lock().unwrap(), ["supertonic-3"], "its own");
    assert!(app.status.contains("Removed"), "{}", app.status);
}

/// A Stop's close can come after the next question was asked by voice: it
/// stops nothing of the new answer — and an earlier answer that ends late
/// is not read over the new one, from its start.
#[test]
fn a_late_close_of_an_earlier_answer_leaves_the_new_one_be() {
    let (mut app, voice, _) = speech_app("speech-late-close");
    asked(&mut app, 1, true);
    delta(&mut app, 1, "The total adds every price. Then");
    // Stop: the turn stays open until the server says it is closed.
    let _ = app.update(Message::Voice(VoiceMsg::StopSpeaking));
    asked(&mut app, 2, true);
    delta(&mut app, 2, "The discount is checked first. Then");
    assert!(app.voice.speech.is_speaking());
    let before = voice.texts().len();
    // The first answer's close lands now.
    ended(&mut app, 1, StreamOutcome::Stopped);
    assert!(app.voice.speech.is_speaking(), "the new answer goes on");
    delta(&mut app, 2, " it is applied. And");
    assert_eq!(voice.texts().len(), before + 1, "{:?}", voice.texts());
    // An earlier answer that ends late, Done, is not read at all.
    let said = voice.texts().len();
    app.proj.ask_turns[0].streaming = true;
    ended(&mut app, 1, StreamOutcome::Done);
    assert_eq!(voice.texts().len(), said, "{:?}", voice.texts());
}

/// With the microphone on, a voice that fails as the answer ends still
/// leaves the microphone to open: the reader did not turn it off.
#[test]
fn the_microphone_survives_a_voice_that_fails() {
    let (mut app, voice, _) = speech_app("speech-keep-listening-fails");
    let model = app.voice.prefs.model();
    let store = app.voice.store.clone().unwrap();
    std::fs::create_dir_all(store.dir()).unwrap();
    std::fs::write(store.path(model), b"a model").unwrap();
    app.voice.open_mic = |_, _| Ok(Box::new(Quiet) as Box<dyn crate::app::voice::Listening>);
    app.ask_view = AskView::Compact;
    // On already, as when the question was said.
    app.voice.mic_on = true;
    asked(&mut app, 1, true);
    // The answer ends while its sentence is still being made, and that
    // sentence fails: clew-speak is gone.
    let _ = app.on_ask_delta(1, "The total adds every price.".into());
    *voice.fail.lock().unwrap() = Some(SayError::Voice("the voice ended unexpectedly".into()));
    let task = app.on_ask_stream_ended(1, StreamOutcome::Done);
    settle(&mut app, task);
    assert!(!app.voice.speech.is_speaking());
    assert!(
        matches!(app.voice.phase, VoicePhase::Listening { .. }),
        "{:?} — {}",
        app.voice.phase,
        app.status
    );
}

/// The time an output has nothing to play is no stall: a sentence made
/// after a long wait, its device still reporting an old hiccup, plays on.
#[test]
fn a_wait_between_sentences_is_no_stall() {
    let (mut app, _voice, output) = speech_app("speech-gap");
    asked(&mut app, 1, true);
    delta(&mut app, 1, "This is. Then");
    let tick = |app: &mut App| {
        let task = app.update(Message::Voice(VoiceMsg::SpeakTick));
        settle(app, task);
    };
    // All of it played; the device reported a hiccup it played through.
    {
        let mut o = output.lock().unwrap();
        o.progress += 200;
        o.idle = true;
        o.error = Some("the speaker failed: an underrun".into());
    }
    tick(&mut app);
    // A long wait for the next sentence (longer than either limit).
    std::thread::sleep(std::time::Duration::from_millis(400));
    tick(&mut app);
    let opened = output.lock().unwrap().opened;
    // The next sentence comes, and a tick lands before it starts playing.
    delta(&mut app, 1, " this is the second. And");
    tick(&mut app);
    assert!(app.voice.speech.is_speaking(), "{}", app.status);
    assert_eq!(output.lock().unwrap().opened, opened, "not opened again");
}

/// An output that stops playing is found out while sentences still come
/// to it: each one given to it is no time it played.
#[test]
fn a_stopped_output_is_found_out_while_sentences_come() {
    let (mut app, _voice, output) = speech_app("speech-stuck-output");
    asked(&mut app, 1, true);
    for i in 0..12 {
        delta(&mut app, 1, &format!("Sentence number {i} is here. "));
        std::thread::sleep(std::time::Duration::from_millis(80));
        let task = app.update(Message::Voice(VoiceMsg::SpeakTick));
        settle(&mut app, task);
    }
    assert!(
        output.lock().unwrap().opened >= 2,
        "the stopped output was never found out"
    );
}

/// Speech ends with the conversation it belongs to: a new one, another
/// session, another project — also once its answer is written.
#[test]
fn speech_ends_with_its_conversation() {
    let (mut app, voice, _) = speech_app("speech-new-session");
    asked(&mut app, 1, true);
    delta(&mut app, 1, "The total adds every price. Then it rounds.");
    ended(&mut app, 1, StreamOutcome::Done);
    assert!(app.voice.speech.is_speaking());
    let task = app.update(Message::Ask(AskMsg::NewSession));
    settle(&mut app, task);
    assert!(!app.voice.speech.is_speaking());
    let _ = voice;
}

/// A question queued while a spoken answer came in is asked once Clew has
/// said that answer, not as soon as its last words have come: asked then,
/// as a question asked anew it stopped Clew mid-answer, and the rest of
/// what the reader was listening to went unsaid. Its Send now still asks
/// it at once, over what is being said.
#[test]
fn a_queued_question_waits_for_the_answer_to_be_said() {
    let (mut app, voice, output) = speech_app("speech-queue-waits");
    let root = app.proj.project.as_ref().unwrap().root.clone();
    app.proj.ask_pins.push(crate::app::model::AskPin {
        rel: "README.md".into(),
        file: root.join("README.md"),
        line: 1,
        code: "# shop".into(),
    });
    app.llm_config_cache = Some(Some(super::unreachable_llm()));
    let answered = |app: &mut App, question: &str| {
        let stream = app.mint_request_id();
        asked(app, stream, true);
        app.proj.link.agent_stream = Some(stream);
        delta(app, stream, "The total adds every price. Then");
        app.proj.ask_input = question.into();
        let _ = app.update(Message::Ask(AskMsg::Submit));
        delta(app, stream, " it rounds.");
        let task = app.update(Message::Ask(AskMsg::AgentTurnEnded {
            stamp: app.stamp(),
            stream,
            outcome: StreamOutcome::Done,
        }));
        settle(app, task);
    };
    answered(&mut app, "and the tax?");
    assert!(app.voice.speech.is_speaking(), "stopped mid-answer");
    assert_eq!(voice.texts().len(), 2, "{:?}", voice.texts());
    assert_eq!(
        app.proj.ask_queue,
        vec![("and the tax?".to_string(), false)],
        "asked over the answer being said"
    );
    // Said: the next is asked. (Its answer, from a model never reached, is
    // not waited for.)
    output.lock().unwrap().idle = true;
    let _ = app.update(Message::Voice(VoiceMsg::SpeakTick));
    std::thread::sleep(std::time::Duration::from_millis(400));
    let _ = app.update(Message::Voice(VoiceMsg::SpeakTick));
    assert!(!app.voice.speech.is_speaking());
    assert!(app.proj.ask_queue.is_empty(), "not asked once said");
    assert!(app.proj.inflight.ask_retrieval.is_some(), "{}", app.status);
    let _ = app.update(Message::Ask(AskMsg::Stop));

    // Send now: asked at once, what is being said stopped for it.
    answered(&mut app, "and the discount?");
    assert!(app.voice.speech.is_speaking());
    let _ = app.update(Message::Ask(AskMsg::SendQueuedNow(0)));
    assert!(!app.voice.speech.is_speaking());
    assert!(app.proj.ask_queue.is_empty(), "Send now waited");
    assert!(app.proj.inflight.ask_retrieval.is_some(), "{}", app.status);
}

/// Deleting the session on screen ends what is said of it — another
/// session's deletion does not.
#[test]
fn speech_ends_with_the_session_deleted() {
    let (mut app, _voice, _) = speech_app("speech-delete-session");
    app.proj.ask_session = Some(7);
    asked(&mut app, 1, true);
    delta(&mut app, 1, "The total adds every price. Then it rounds.");
    ended(&mut app, 1, StreamOutcome::Done);
    assert!(app.voice.speech.is_speaking());
    let task = app.update(Message::Ask(AskMsg::DeleteSession(8)));
    settle(&mut app, task);
    assert!(app.voice.speech.is_speaking(), "another session went");
    let task = app.update(Message::Ask(AskMsg::DeleteSession(7)));
    settle(&mut app, task);
    assert!(!app.voice.speech.is_speaking());
}

/// Each sentence comes to the output at the output's own rate: made at it
/// off the UI thread, not on it.
#[test]
fn sentences_come_at_the_outputs_rate() {
    let (mut app, voice, output) = speech_app("speech-rate");
    *voice.rate.lock().unwrap() = 2000;
    asked(&mut app, 1, true);
    delta(&mut app, 1, "This is. That is. Third");
    let script = output.lock().unwrap();
    assert!(!script.rates.is_empty());
    assert!(
        script.rates.iter().all(|r| *r == 1000),
        "{:?}",
        script.rates
    );
    // Two words, made as 400 samples at 2 kHz: 200 at the output's 1 kHz —
    // each sentence, however many parts it came in.
    let total: usize = script.played.iter().sum();
    assert!(
        total >= 200 && total.is_multiple_of(200),
        "{:?}",
        script.played
    );
}

/// A voice that streams is heard as it speaks: each part is played as it
/// comes, at the output's rate, and the next sentence is made only once the
/// last part of this one is in.
#[test]
fn a_streaming_voice_is_played_part_by_part() {
    // At the output's own rate: each part played as it was made.
    let (mut app, voice, output) = speech_app("speech-parts");
    *voice.parts.lock().unwrap() = 2;
    asked(&mut app, 1, true);
    delta(&mut app, 1, "This is the first. That is the second. Then");
    let script = output.lock().unwrap();
    assert!(script.played.len() >= 3, "{:?}", script.played);
    assert!(
        script.rates.iter().all(|r| *r == 1000),
        "{:?}",
        script.rates
    );
    // Four words each: 400 samples at the output's rate, sentence by
    // sentence, whatever the parts — all of the first before any of the
    // second (each sentence's samples are the tenth of its turn).
    let total: usize = script.played.iter().sum();
    assert_eq!(total, 800, "{:?}", script.played);
    let turns: Vec<f32> = script
        .rest
        .iter()
        .map(|s| (s * 10.0).round())
        .filter(|t| *t > 0.0)
        .collect();
    assert!(
        turns.windows(2).all(|w| w[0] <= w[1]),
        "sentences interleaved"
    );
    assert_eq!(turns.first(), Some(&1.0));
    assert_eq!(turns.last(), Some(&2.0));
    assert_eq!(voice.texts(), ["This is the first.", "That is the second."]);
}

/// However small its parts — a sample at a time — and whatever its rate, a
/// voice that streams is heard as its sentences resampled whole would be:
/// nothing of a part lost at its edges, however little a part makes.
#[test]
fn the_smallest_parts_at_another_rate_are_heard_whole() {
    let (mut app, voice, output) = speech_app("speech-sample-parts");
    *voice.rate.lock().unwrap() = 1500;
    *voice.parts.lock().unwrap() = usize::MAX;
    asked(&mut app, 1, true);
    delta(&mut app, 1, "This is the first. That is the second. Then");
    assert_eq!(voice.texts(), ["This is the first.", "That is the second."]);
    // Four words each, 600 samples at 1.5 kHz, the tenth of their turn.
    let whole: Vec<f32> = [0.1f32, 0.2]
        .iter()
        .flat_map(|turn| clew_voice::audio::resample(&[*turn; 600], 1500, 1000))
        .collect();
    let script = output.lock().unwrap();
    assert!(
        script.rates.iter().all(|r| *r == 1000),
        "{:?}",
        script.rates
    );
    // Given a sample at a time, some parts make a single sample.
    assert!(script.played.contains(&1), "{:?}", script.played);
    assert_eq!(script.rest, whole);
}

/// A sentence's parts are played as they come, and the next sentence is
/// not asked for until the last of them is in: one sentence is made at a
/// time, whatever order the parts are handled in.
#[test]
fn the_next_sentence_waits_for_the_last_part() {
    let (mut app, voice, output) = speech_app("speech-parts-wait");
    *voice.parts.lock().unwrap() = 2;
    asked(&mut app, 1, true);
    let task = app.on_ask_delta(1, "This is the first. That is the second. Then".into());
    let spoken: Vec<Message> = run_task(task)
        .into_iter()
        .filter(|m| matches!(m, Message::Voice(VoiceMsg::Spoken { .. })))
        .collect();
    assert_eq!(voice.texts(), ["This is the first."]);
    let parts = spoken
        .iter()
        .filter(|m| matches!(m, Message::Voice(VoiceMsg::Spoken { last: false, .. })))
        .count();
    assert_eq!(parts, 2, "two parts, then the end");
    for message in spoken {
        let last = matches!(message, Message::Voice(VoiceMsg::Spoken { last: true, .. }));
        let next = app.update(message);
        if last {
            settle(&mut app, next);
        } else {
            // A part played, and nothing more asked for: not by the part,
            // nor by the tick that finds the output has played all it was
            // given — the rest of the sentence is still being made.
            assert!(run_task(next).is_empty());
            output.lock().unwrap().idle = true;
            let tick = app.update(Message::Voice(VoiceMsg::SpeakTick));
            settle(&mut app, tick);
            assert_eq!(voice.texts().len(), 1);
            assert!(app.voice.speech.preparing(), "the rest is still to come");
            output.lock().unwrap().idle = false;
        }
    }
    assert_eq!(voice.texts(), ["This is the first.", "That is the second."]);
    assert!(output.lock().unwrap().played.len() >= 4);
}

/// A voice's name reads in the interface's language when it is a
/// description, and as it is when it is a person's.
#[test]
fn voice_names_read_in_the_interfaces_language() {
    use crate::app::choices::voice_called;
    use crate::i18n::Lang;
    assert_eq!(voice_called(Lang::Fr, "F2"), "Voix féminine 2");
    assert_eq!(voice_called(Lang::En, "M3"), "Male Voice 3");
    assert_eq!(
        voice_called(Lang::Ja, "M3"),
        crate::i18n::format(
            crate::i18n::lookup_in(Lang::Ja, "Male Voice {n}"),
            &[("n", &"3")]
        )
    );
    assert_ne!(voice_called(Lang::Ja, "M3"), "Male Voice 3");
    // A person's name, as it is.
    assert_eq!(voice_called(Lang::Zh, "Ono Anna"), "Ono Anna");
}

/// A project to ask in by retrieval: a selection pinned as its grounding (no
/// index needed), and a chat model that is never reached.
fn retrieval_app(tag: &str) -> App {
    let (mut app, _voice, _) = speech_app(tag);
    let root = app.proj.project.as_ref().unwrap().root.clone();
    app.proj.ask_pins.push(crate::app::model::AskPin {
        rel: "README.md".into(),
        file: root.join("README.md"),
        line: 1,
        code: "# shop".into(),
    });
    app.llm_config_cache = Some(Some(super::unreachable_llm()));
    app
}

/// An agent turn on `stream`, for `question` asked aloud or typed, that
/// fails at once: what falls back to the index, as a task.
fn agent_fails(app: &mut App, spoken: bool) -> Task<Message> {
    let stream = app.mint_request_id();
    asked(app, stream, spoken);
    app.proj.link.agent_stream = Some(stream);
    app.update(Message::Ask(AskMsg::AgentTurnEnded {
        stamp: app.stamp(),
        stream,
        outcome: StreamOutcome::Failed("agent unavailable".into()),
    }))
}

/// Whether the newest turn's question was said aloud — its answer read.
fn newest_spoken(app: &App) -> bool {
    app.proj.ask_turns.last().expect("a turn").spoken
}

/// An agent turn that fails at once falls back to the index — and the
/// answer to a question said aloud is said aloud there too, whatever is
/// typed into the input while the index is read.
#[test]
fn the_fallback_answer_to_a_spoken_question_is_spoken() {
    let mut app = retrieval_app("speech-fallback");
    let task = agent_fails(&mut app, true);
    assert!(app.proj.asking, "the index took the question over");
    let _ = app.update(Message::Ask(AskMsg::InputChanged("and the tax".into())));
    settle(&mut app, task);
    assert_eq!(app.proj.ask_turns.len(), 1, "the fallback's own turn");
    assert!(newest_spoken(&app), "its answer is read aloud");
}

/// The next question, said into the input while an agent turn runs, is
/// still one said when that turn falls back — and the fallback's answer to
/// a typed question is not read.
#[test]
fn a_question_said_meanwhile_keeps_its_voice() {
    let mut app = retrieval_app("speech-said-meanwhile");
    app.proj.ask_input = "and the tax?".into();
    app.proj.ask_spoken = true;
    let task = agent_fails(&mut app, false);
    settle(&mut app, task);
    assert!(
        !newest_spoken(&app),
        "a typed question's answer is not read"
    );
    assert_eq!(app.proj.ask_input, "and the tax?");
    assert!(app.proj.ask_spoken, "the question said meanwhile still is");
}

/// A question said aloud takes its voice with it when asked: stopped while
/// the index is read, the next one typed is not taken for one said. One
/// that fails comes back into the input as said.
#[test]
fn a_spoken_question_takes_its_voice_with_it() {
    let mut app = retrieval_app("speech-flag-taken");
    app.proj.ask_input = "what does total do?".into();
    app.proj.ask_spoken = true;
    let retrieving = app.update(Message::Ask(AskMsg::Submit));
    assert!(app.proj.asking);
    assert!(!app.proj.ask_spoken, "the question took it");
    assert!(
        run_task(retrieving)
            .iter()
            .any(|m| matches!(m, Message::Ask(AskMsg::Retrieved { spoken: true, .. }))),
        "to its retrieval"
    );
    let _ = app.update(Message::Ask(AskMsg::Stop));
    // Its retrieval fails: it is back, still the question said.
    app.proj.ask_input = "what does total do?".into();
    app.proj.ask_spoken = true;
    let _ = app.update(Message::Ask(AskMsg::Submit));
    let stream = app.proj.inflight.ask_retrieval.as_ref().unwrap().0;
    let _ = app.on_ask_retrieved(
        stream,
        "what does total do?".into(),
        true,
        None,
        Err("timed out".into()),
    );
    assert_eq!(app.proj.ask_input, "what does total do?");
    assert!(app.proj.ask_spoken);
}

/// With MCP servers to reach first, a question said aloud is still one
/// said once they answer, whatever is typed meanwhile.
#[test]
fn a_spoken_question_waits_for_mcp_servers_with_its_voice() {
    let data = test_dir("speech-mcp-data");
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&data).unwrap();
    let _env = data_dir_override(&data);
    // A server to reach first, which is not there: it answers at once.
    std::fs::write(
        data.join("config.toml"),
        "[mcp.servers.gone]\ncommand = \"/nonexistent/clew-mcp-server\"\n",
    )
    .unwrap();
    let mut app = retrieval_app("speech-mcp-gather");
    let _rx = super::attach_server(&mut app);
    app.proj.ask_input = "what does total do?".into();
    app.proj.ask_spoken = true;
    let gathering = app.update(Message::Ask(AskMsg::Submit));
    assert!(
        app.proj.inflight.ask_gather.is_some(),
        "the servers are reached first"
    );
    let _ = app.update(Message::Ask(AskMsg::InputChanged("typed".into())));
    // The servers answered (the one there is not): the turn starts — its
    // pump left alone, as no server answers it here.
    let gathered = run_task(gathering)
        .into_iter()
        .find(|m| matches!(m, Message::Ask(AskMsg::McpGathered { .. })))
        .expect("the servers answered");
    let _pump = app.update(gathered);
    assert!(newest_spoken(&app));
}

/// While a voice model's files are removed — or downloaded — in any
/// window, nothing is said with it: what would be is passed over.
#[test]
fn nothing_is_said_with_a_model_being_removed() {
    let (mut app, voice, _) = speech_app("speech-removing");
    let store = app.voice.store.clone().unwrap();
    let model = speech::find("supertonic-3").unwrap();
    let claim = Claim::take(speech::dir(&store, model), ClaimedFor::Download).unwrap();
    asked(&mut app, 1, true);
    delta(&mut app, 1, "This is. That is. Third");
    assert!(voice.texts().is_empty());
    assert!(!app.status.contains("download"), "{}", app.status);
    assert_eq!(app.voice.speech.blocked, None, "no Download for it either");
    drop(claim);
    // Removing a model being downloaded is refused, saying so.
    let claim = Claim::take(speech::dir(&store, model), ClaimedFor::Download).unwrap();
    let task = app.update(Message::Voice(VoiceMsg::RemoveSpeech("supertonic-3")));
    settle(&mut app, task);
    assert!(app.speech_installed(model));
    assert!(app.status.contains("already downloading"), "{}", app.status);
    drop(claim);
}

/// A model being removed says so to a second Remove, here or in another
/// window, and to a download — not that it is downloading.
#[test]
fn a_model_being_removed_says_so() {
    let (mut app, _voice, _) = speech_app("speech-removed-twice");
    let removing = app.update(Message::Voice(VoiceMsg::RemoveSpeech("supertonic-3")));
    let _ = app.update(Message::Voice(VoiceMsg::RemoveSpeech("supertonic-3")));
    assert!(app.status.contains("being removed"), "{}", app.status);
    app.status.clear();
    let _ = app.update(Message::Voice(VoiceMsg::DownloadSpeech("supertonic-3")));
    assert!(app.status.contains("being removed"), "{}", app.status);
    settle(&mut app, removing);
    assert!(app.status.starts_with("Removed"), "{}", app.status);
}

/// Removing a model ends what is being said with it — not what another
/// model says.
#[test]
fn removing_a_model_ends_only_what_it_says() {
    let (mut app, _voice, _) = speech_app("speech-remove-other");
    asked(&mut app, 1, true);
    delta(&mut app, 1, "The total adds every price. Then it rounds.");
    ended(&mut app, 1, StreamOutcome::Done);
    assert!(app.voice.speech.is_speaking());
    let task = app.update(Message::Voice(VoiceMsg::RemoveSpeech("kokoro-v1.1-zh")));
    settle(&mut app, task);
    assert!(!app.speech_installed(speech::find("kokoro-v1.1-zh").unwrap()));
    assert!(
        app.voice.speech.is_speaking(),
        "another model's speech goes on"
    );
    let task = app.update(Message::Voice(VoiceMsg::RemoveSpeech("supertonic-3")));
    settle(&mut app, task);
    assert!(!app.voice.speech.is_speaking());
}

/// Each window saves the voice setting it changed, and only that: a
/// window whose settings are older than another's keeps the other's.
#[test]
fn windows_keep_each_others_voice_settings() {
    let data = test_dir("speech-two-windows-data");
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&data).unwrap();
    let _env = data_dir_override(&data);
    let (mut first, _, _) = speech_app("speech-window-a");
    let (mut second, _, _) = speech_app("speech-window-b");
    let _ = first.update(Message::Voice(VoiceMsg::SetSpeed(1.25)));
    let task = first.update(Message::Voice(VoiceMsg::PickSpeechVoice {
        model: "supertonic-3",
        voice: 6,
    }));
    settle(&mut first, task);
    // The second window still reads 1× and the default voice.
    let _ = second.update(Message::Voice(VoiceMsg::SetSpeak(ReadAloud::Always)));
    let _ = second.update(Message::Voice(VoiceMsg::SetRunCommands(false)));
    let read = VoicePrefs::load();
    assert_eq!(read.speed, 1.25);
    assert_eq!(read.voice_for(speech::find("supertonic-3").unwrap()), 6);
    assert_eq!(read.read_aloud, ReadAloud::Always);
    assert!(!read.run_commands);
}

thread_local! {
    /// How long the talking microphone has been quiet since words were
    /// said over Clew; `None` while none were.
    static TALK: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) };
    /// Where an unbroken run of speech said over Clew began, in seconds;
    /// `None` while there was none — whatever [`TALK`] says.
    static OVER: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) };
    /// Whether the microphone was opened to take Clew's own voice out.
    static CANCELLED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Whether the microphone has gone away.
    static GONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// How many times a microphone was opened.
    static OPENED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many seconds of what was heard the recognizer was given, by the
/// words it hears: it works off the test's thread.
static GIVEN: std::sync::LazyLock<Mutex<std::collections::HashMap<String, f32>>> =
    std::sync::LazyLock::new(Default::default);

fn given(heard: &str) -> Option<f32> {
    GIVEN.lock().unwrap().get(heard).copied()
}

/// A microphone the test talks into ([`TALK`]).
struct Talker;

impl crate::app::voice::Listening for Talker {
    fn level(&self) -> f32 {
        0.2
    }
    fn silence_after_speech(&self) -> Option<f32> {
        TALK.with(|t| t.get())
    }
    fn speech_over(&self) -> Option<f32> {
        OVER.with(|o| o.get())
    }
    fn recent(&self, _seconds: f32) -> (Vec<f32>, u32) {
        (Vec::new(), 16_000)
    }
    fn full(&self) -> bool {
        false
    }
    fn error(&self) -> Option<String> {
        GONE.with(|g| g.get())
            .then(|| "the microphone went away".to_string())
    }
    fn take(&mut self) -> clew_voice::capture::Recording {
        heard()
    }
    fn stop(self: Box<Self>) -> clew_voice::capture::Recording {
        heard()
    }
}

/// What [`Talker`] heard.
fn heard() -> clew_voice::capture::Recording {
    // A blip of what was left of Clew's voice at a quarter of a second;
    // then quiet; a second said from the second; half a second of quiet.
    let said: Vec<f32> = (0..56_000)
        .map(|i| {
            if (4_000..8_000).contains(&i) || (32_000..48_000).contains(&i) {
                0.3 * (i as f32 * 0.07).sin()
            } else {
                0.0
            }
        })
        .collect();
    clew_voice::capture::Recording {
        samples: said,
        rate: 16_000,
    }
}

fn talking_mic(
    _max_seconds: u32,
    cancel_echo: bool,
) -> Result<Box<dyn crate::app::voice::Listening>, String> {
    CANCELLED.with(|c| c.set(cancel_echo));
    OPENED.with(|o| o.set(o.get() + 1));
    Ok(Box::new(Talker))
}

/// A recognizer that hears `0`.
struct Hears(String);

impl crate::app::voice::Transcriber for Hears {
    fn transcribe(
        &self,
        _model: &Path,
        audio: &[f32],
        _options: &clew_voice::whisper::Options,
        _cancel: &AtomicBool,
    ) -> Result<String, String> {
        GIVEN
            .lock()
            .unwrap()
            .insert(self.0.clone(), audio.len() as f32 / 16_000.0);
        Ok(self.0.clone())
    }
}

/// Clew reading an answer aloud with the microphone on, to be talked over;
/// what the reader is heard to say is `heard`.
fn talked_over(tag: &str, heard: &str) -> (App, Arc<Mutex<OutputScript>>) {
    let (mut app, output) = reading_with_mic(tag, heard);
    ended(&mut app, 1, StreamOutcome::Done);
    assert!(app.voice.speech.is_speaking());
    (app, output)
}

/// An answer read aloud, still coming, the microphone listening through
/// it — the reader may talk over Clew — and hearing `heard`.
fn reading_with_mic(tag: &str, heard: &str) -> (App, Arc<Mutex<OutputScript>>) {
    let (mut app, _voice, output) = speech_app(tag);
    let model = app.voice.prefs.model();
    let store = app.voice.store.clone().unwrap();
    std::fs::create_dir_all(store.dir()).unwrap();
    std::fs::write(store.path(model), b"a model").unwrap();
    app.voice.open_mic = talking_mic;
    app.voice.transcriber = Arc::new(Hears(heard.into()));
    app.ask_view = AskView::Compact;
    TALK.with(|t| t.set(None));
    OVER.with(|o| o.set(None));
    GONE.with(|g| g.set(false));
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    keep_listening(&mut app);
    assert!(
        CANCELLED.with(|c| c.get()),
        "opened to take Clew's voice out"
    );
    asked(&mut app, 1, true);
    delta(
        &mut app,
        1,
        "The total adds every price. Then the discount is taken off.",
    );
    // Clew speaks, and the microphone listens through it.
    assert!(app.voice.speech.is_speaking());
    assert!(
        matches!(app.voice.phase, VoicePhase::Listening { .. }),
        "listening while Clew speaks: {:?}",
        app.voice.phase
    );
    (app, output)
}

/// The reader talks over Clew — an unbroken run of speech from the second
/// second, as [`Talker`] records it — and has been quiet since for
/// `quiet` seconds.
fn talk(quiet: Option<f32>) {
    TALK.with(|t| t.set(quiet));
    OVER.with(|o| o.set(Some(2.0)));
}

fn voice_tick(app: &mut App) {
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    settle(app, task);
}

/// Talked over, Clew is held at the first words said over it — the
/// microphone listening all along — and stops once they are heard to be
/// the reader's.
#[test]
fn talking_over_clew_holds_it_then_stops_it() {
    let (mut app, output) = talked_over("speech-talk-over", "wait");
    assert!(
        matches!(app.voice.phase, VoicePhase::Listening { .. }),
        "listening while Clew speaks: {:?}",
        app.voice.phase
    );
    // Words said over Clew: it is held.
    talk(Some(0.1));
    voice_tick(&mut app);
    assert!(app.voice.speech.held());
    assert!(output.lock().unwrap().paused, "faded out");
    assert!(app.voice.speech.is_speaking(), "held, not stopped");
    // Held, the output plays nothing: no stall — it is not opened again.
    let opened = output.lock().unwrap().opened;
    for _ in 0..3 {
        std::thread::sleep(std::time::Duration::from_millis(120));
        let task = app.update(Message::Voice(VoiceMsg::SpeakTick));
        settle(&mut app, task);
    }
    assert!(
        app.voice.speech.is_speaking(),
        "not taken for a stalled speaker"
    );
    assert_eq!(output.lock().unwrap().opened, opened, "not opened again");
    assert!(output.lock().unwrap().paused);
    // What was said ends, and is heard: Clew stops.
    talk(Some(crate::app::voice::END_SILENCE + 0.1));
    voice_tick(&mut app);
    assert!(!app.voice.speech.is_speaking(), "{}", app.status);
    assert!(!app.voice.speech.held());
}

/// "Bye, Clew" said over Clew is said to it, but ends listening, not what
/// Clew says: held for it, Clew goes on, and the microphone is off.
#[test]
fn bye_clew_said_over_clew_lets_it_go_on() {
    let (mut app, output) = talked_over("speech-talk-bye", "Bye, Clew.");
    talk(Some(0.1));
    voice_tick(&mut app);
    assert!(app.voice.speech.held());
    talk(Some(crate::app::voice::END_SILENCE + 0.1));
    voice_tick(&mut app);
    assert!(app.voice.speech.is_speaking(), "it goes on");
    assert!(!app.voice.speech.held());
    assert!(!output.lock().unwrap().paused, "faded back in");
    assert!(!app.voice.mic_on, "{}", app.status);
    assert_eq!(app.proj.ask_turns.len(), 1, "nothing asked");
}

/// "Stop Listening" said over Clew only says what does stop listening: Clew
/// goes on, and the microphone listens on.
#[test]
fn the_microphones_label_said_over_clew_lets_it_go_on() {
    let (mut app, _output) = talked_over("speech-talk-label", "Stop listening.");
    talk(Some(0.1));
    voice_tick(&mut app);
    assert!(app.voice.speech.held());
    talk(Some(crate::app::voice::END_SILENCE + 0.1));
    voice_tick(&mut app);
    assert!(app.voice.speech.is_speaking(), "it goes on");
    assert!(app.voice.mic_on);
    assert_eq!(app.status, "Say “Bye, Clew” to stop listening");
}

/// A new answer read aloud while the last is still being said: what is
/// left of the last is not said — what waits to be said is only ever of
/// the newest.
#[test]
fn a_new_answer_takes_over_what_was_left_to_say() {
    let (mut app, voice, output) = speech_app("speech-newest");
    asked(&mut app, 1, true);
    delta(&mut app, 1, "One. Two. Three. Four. Five. Six.");
    ended(&mut app, 1, StreamOutcome::Done);
    assert!(app.voice.speech.is_speaking());
    let opened = output.lock().unwrap().opened;
    asked(&mut app, 2, true);
    delta(&mut app, 2, "Other.");
    ended(&mut app, 2, StreamOutcome::Done);
    assert!(
        output.lock().unwrap().opened > opened,
        "what was left of the last stopped, the new one heard afresh"
    );
    assert_eq!(
        voice.texts().last().map(String::as_str),
        Some("Other."),
        "{:?}",
        voice.texts()
    );
}

/// "Bye, Clew" said with Clew quiet, worked out only once Clew has begun
/// reading and been talked over: what was said over it, dropped with the
/// goodbye, holds it no more — it goes on.
#[test]
fn bye_clew_lets_go_of_what_it_drops_holding_clew() {
    let (mut app, _voice, _output) = speech_app("speech-bye-drops-hold");
    let model = app.voice.prefs.model();
    let store = app.voice.store.clone().unwrap();
    std::fs::create_dir_all(store.dir()).unwrap();
    std::fs::write(store.path(model), b"a model").unwrap();
    app.voice.open_mic = talking_mic;
    app.voice.transcriber = Arc::new(Hears("Bye, Clew.".into()));
    app.ask_view = AskView::Compact;
    TALK.with(|t| t.set(None));
    OVER.with(|o| o.set(None));
    GONE.with(|g| g.set(false));
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    keep_listening(&mut app);
    // "Bye, Clew", said with Clew quiet: worked out meanwhile.
    TALK.with(|t| t.set(Some(crate::app::voice::END_SILENCE + 0.1)));
    let bye = app.update(Message::Voice(VoiceMsg::Tick));
    TALK.with(|t| t.set(None));
    // An answer is read, and talked over: held for what is said over it,
    // which ends, and waits to be worked out.
    asked(&mut app, 1, true);
    delta(&mut app, 1, "The total adds every price. Then it rounds.");
    assert!(app.voice.speech.is_speaking());
    talk(Some(0.1));
    voice_tick(&mut app);
    assert!(app.voice.speech.held(), "held for what is said over it");
    TALK.with(|t| t.set(Some(crate::app::voice::END_SILENCE + 0.1)));
    let _ = app.update(Message::Voice(VoiceMsg::Tick));
    // The goodbye worked out: what was said after it is let go of.
    settle(&mut app, bye);
    assert!(!app.voice.mic_on, "{}", app.status);
    assert!(!app.voice.speech.held(), "not held for what was let go of");
    assert!(app.voice.speech.is_speaking());
}

/// What is left of Clew's own voice once its echo is taken out — bursts
/// the looser test takes for speech, but no unbroken run — neither holds
/// Clew nor ends anything, however long it lasts: nothing is worked out of
/// it, and Clew speaks on.
#[test]
fn what_is_left_of_clews_voice_holds_nothing() {
    let (mut app, output) = talked_over("speech-talk-left", "the total price");
    TALK.with(|t| t.set(Some(crate::app::voice::END_SILENCE + 0.5)));
    OVER.with(|o| o.set(None));
    for _ in 0..3 {
        voice_tick(&mut app);
    }
    assert!(!app.voice.speech.held(), "not held");
    assert!(!output.lock().unwrap().paused);
    assert!(
        matches!(app.voice.phase, VoicePhase::Listening { .. }),
        "still listening: {:?}",
        app.voice.phase
    );
    assert_eq!(given("the total price"), None, "nothing worked out");
    assert!(app.voice.speech.is_speaking());
    assert_eq!(app.proj.ask_turns.len(), 1, "nothing asked");
}

/// What is worked out of words said over Clew starts where they began —
/// half a second before — not with what was heard of Clew before them.
#[test]
fn what_was_said_over_clew_is_worked_out_from_where_it_began() {
    let (mut app, _output) = talked_over("speech-talk-from", "wait for me");
    talk(Some(0.1));
    voice_tick(&mut app);
    assert!(app.voice.speech.held());
    talk(Some(crate::app::voice::END_SILENCE + 0.1));
    voice_tick(&mut app);
    // The second said from the second, with the padding speech is given:
    // 300 ms before, 450 after — not the blip at a quarter of a second.
    let given = given("wait for me").expect("worked out");
    assert!((given - 1.75).abs() < 0.05, "{given} s");
    assert!(!app.voice.speech.is_speaking(), "the reader's: Clew stops");
}

/// Words said as Clew waits, silent, for more of an answer — all of it so
/// far said, the rest still coming — are said over Clew as the window shows
/// it speaking: "close" stops it, and nothing more. But no voice of Clew's
/// is in them: words that repeat Clew's are the reader's, not its echo;
/// and nothing heard in them — a cough — lets Clew go on. Said just as
/// Clew fell quiet, its voice may still be in them: words that repeat its
/// own are its echo, and Clew goes on.
#[test]
fn words_said_as_clew_waits_for_more_hold_none_of_its_voice() {
    let quiet = std::time::Duration::from_secs(2);
    let just = std::time::Duration::from_millis(100);
    for (tag, said, ago) in [
        ("speech-talk-quiet", "Close.", quiet),
        (
            "speech-talk-quiet-echo",
            "The total adds every price.",
            quiet,
        ),
        ("speech-talk-quiet-cough", "", quiet),
        (
            "speech-talk-just-quiet",
            "The total adds every price.",
            just,
        ),
    ] {
        let (mut app, output) = reading_with_mic(tag, said);
        output.lock().unwrap().idle = true;
        app.voice.speech.last_heard_for_test(ago);
        assert!(app.voice.speech.is_speaking(), "{tag}: waiting for more");
        assert_eq!(
            app.voice.speech.heard_within(std::time::Duration::ZERO),
            ago == just,
            "{tag}"
        );
        app.proj.find.open = true;
        talk(Some(0.1));
        voice_tick(&mut app);
        assert!(app.voice.speech.held(), "{tag}: held while it is said");
        talk(Some(crate::app::voice::END_SILENCE + 0.1));
        voice_tick(&mut app);
        assert!(app.proj.find.open, "{tag}: {}", app.status);
        match (said, ago == just) {
            ("Close.", _) => {
                assert!(!app.voice.speech.is_speaking(), "{tag}: not stopped");
                assert_eq!(app.status, "Stopped speaking", "{tag}");
            }
            ("", _) | (_, true) => {
                assert!(app.voice.speech.is_speaking(), "{tag}: stopped");
                assert!(!app.voice.speech.held(), "{tag}: still held");
                assert_ne!(app.status, "Stopped speaking", "{tag}");
            }
            _ => assert!(
                !app.voice.speech.is_speaking(),
                "{tag}: taken for Clew's own"
            ),
        }
    }
}

/// "Stop" talked over Clew as the answer it reads is still being written
/// stops that too, and is not asked of Ask; "cancel" only stops Clew — as
/// does "stop" while the agent writing the answer asks the reader
/// something: its question stays to be answered.
#[test]
fn stop_talked_over_clew_stops_the_answer_being_written() {
    for (tag, said, asks, stops) in [
        ("speech-talk-stop-writing", "Stop.", false, true),
        ("speech-talk-cancel-writing", "Cancel.", false, false),
        ("speech-talk-stop-asking", "Stop.", true, false),
    ] {
        let (mut app, _output) = reading_with_mic(tag, said);
        app.proj.asking = true;
        if asks {
            app.proj.ask_turns[0]
                .extras
                .approvals
                .push(crate::app::model::Approval {
                    key: crate::app::model::ApprovalKey::Mcp { call: 1 },
                    mark: None,
                    title: "files wants to write".into(),
                    detail: String::new(),
                    options: vec![crate::app::model::ApprovalOption {
                        id: "allow".into(),
                        label: "Allow".into(),
                        allows: true,
                        always: false,
                    }],
                });
            assert!(app.first_approval().is_some(), "{tag}");
            // Put away: it comes back for the question.
            app.ask_view = crate::app::model::AskView::Hidden;
        }
        talk(Some(0.1));
        voice_tick(&mut app);
        assert!(app.voice.speech.held(), "{tag}");
        talk(Some(crate::app::voice::END_SILENCE + 0.1));
        voice_tick(&mut app);
        assert!(!app.voice.speech.is_speaking(), "{tag}: Clew not stopped");
        assert_eq!(app.proj.asking, !stops, "{tag}: the answer stopped or not");
        assert!(app.proj.ask_queue.is_empty(), "{tag}: asked of Ask");
        assert_eq!(app.proj.ask_turns.len(), 1, "{tag}: asked of Ask");
        if asks {
            assert!(app.first_approval().is_some(), "{tag}: its question lost");
            assert!(app.ask_view.is_open(), "{tag}: its question not shown");
        }
        assert_eq!(app.status, "Stopped speaking", "{tag}");
    }
}

/// A word that puts away, talked over Clew as it reads ("close"), stops it
/// and does nothing more: the find bar under it stays open. A command
/// waiting for a yes is declined with it, as Esc declines it. So does a
/// word that stops Clew ("stop", "别说了"): it is not asked of Ask.
#[test]
fn a_word_that_closes_talked_over_clew_only_stops_it() {
    for (tag, said, waiting) in [
        ("speech-talk-close", "Close.", false),
        ("speech-talk-close-asked", "Close it.", true),
        ("speech-talk-stop", "Stop.", false),
        ("speech-talk-stop-zh", "别说了。", false),
        ("speech-talk-stop-asked", "That's enough.", true),
    ] {
        let (mut app, _output) = talked_over(tag, said);
        app.proj.find.open = true;
        if waiting {
            app.voice.confirm = Some(crate::app::voice::Waiting::Command("Settings".into()));
        }
        talk(Some(0.1));
        voice_tick(&mut app);
        assert!(app.voice.speech.held(), "{tag}");
        talk(Some(crate::app::voice::END_SILENCE + 0.1));
        voice_tick(&mut app);
        assert!(!app.voice.speech.is_speaking(), "{tag}: Clew not stopped");
        assert!(app.proj.find.open, "{tag}: the find bar closed");
        assert!(app.voice.confirm.is_none(), "{tag}: still asked");
        assert_eq!(app.proj.ask_turns.len(), 1, "{tag}: asked of Ask");
        let status = if waiting {
            "Didn't run Settings"
        } else {
            "Stopped speaking"
        };
        assert_eq!(app.status, status, "{tag}");
    }
}

/// Where words said over Clew began is of what that microphone heard: one
/// opened afresh — the last gone away while Clew was held — keeps all it
/// hears.
#[test]
fn where_words_over_clew_began_goes_with_the_microphone() {
    let (mut app, _output) = talked_over("speech-talk-gone", "start again please");
    talk(Some(0.1));
    voice_tick(&mut app);
    assert!(app.voice.speech.held());
    GONE.with(|g| g.set(true));
    voice_tick(&mut app);
    assert!(!app.voice.mic_on, "{}", app.status);
    GONE.with(|g| g.set(false));
    // Pressed again — not the key repeating.
    std::thread::sleep(crate::app::voice::TOGGLE_DEBOUNCE + std::time::Duration::from_millis(50));
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(
        matches!(app.voice.phase, VoicePhase::Listening { .. }),
        "{:?} {}",
        app.voice.phase,
        app.status
    );
    // Said into the new microphone, Clew still held: all of it is heard,
    // from the blip at a quarter of a second.
    TALK.with(|t| t.set(Some(crate::app::voice::END_SILENCE + 0.1)));
    voice_tick(&mut app);
    let given = given("start again please").expect("worked out");
    assert!((given - 3.45).abs() < 0.05, "{given} s");
}

/// The microphone that hears Clew is kept open while it may be: after words
/// said over Clew, and after a while with nothing said — opened anew, its
/// echo canceller would learn the room again, and let Clew's voice through
/// meanwhile.
#[test]
fn the_microphone_hearing_clew_is_kept_open() {
    let (mut app, _output) = talked_over("speech-talk-kept", "the total adds every price");
    let opened = OPENED.with(|o| o.get());
    talk(Some(0.1));
    voice_tick(&mut app);
    assert!(app.voice.speech.held());
    talk(Some(crate::app::voice::END_SILENCE + 0.1));
    voice_tick(&mut app);
    assert!(app.voice.speech.is_speaking() && !app.voice.speech.held());
    assert!(matches!(app.voice.phase, VoicePhase::Listening { .. }));
    // A while with nothing said: the quiet is let go.
    TALK.with(|t| t.set(None));
    OVER.with(|o| o.set(None));
    let long_ago = std::time::Duration::from_secs_f32(crate::app::voice::NO_SPEECH_TIMEOUT + 1.0);
    app.voice.phase = VoicePhase::Listening {
        since: std::time::Instant::now() - long_ago,
        level: 0.0,
    };
    voice_tick(&mut app);
    assert!(
        matches!(app.voice.phase, VoicePhase::Listening { since, .. } if since.elapsed() < long_ago),
        "listening afresh: {:?}",
        app.voice.phase
    );
    assert_eq!(OPENED.with(|o| o.get()), opened, "never opened anew");
}

/// What is heard over Clew that is only Clew's own words, heard back —
/// echo the canceller left — lets it go on where it was held.
#[test]
fn clews_own_words_heard_back_let_it_go_on() {
    let (mut app, output) = talked_over("speech-talk-echo", "the total adds every price");
    talk(Some(0.1));
    voice_tick(&mut app);
    assert!(app.voice.speech.held());
    talk(Some(crate::app::voice::END_SILENCE + 0.1));
    voice_tick(&mut app);
    assert!(app.voice.speech.is_speaking(), "it goes on");
    assert!(!app.voice.speech.held());
    assert!(!output.lock().unwrap().paused, "faded back in");
    assert!(app.proj.ask_turns.len() == 1, "nothing asked");
}

/// Held, and what was said never heard — the microphone gone quiet — Clew
/// goes on by itself.
#[test]
fn a_hold_never_answered_lets_clew_go_on() {
    let (mut app, output) = talked_over("speech-talk-timeout", "wait");
    talk(Some(0.1));
    voice_tick(&mut app);
    assert!(app.voice.speech.held());
    app.voice
        .speech
        .hold_since_for_test(std::time::Duration::from_secs(60));
    let task = app.update(Message::Voice(VoiceMsg::SpeakTick));
    settle(&mut app, task);
    assert!(!app.voice.speech.held());
    assert!(!output.lock().unwrap().paused);
}

/// Talking over Clew turned off: the microphone is opened as it was, with
/// nothing taken out, and waits while Clew speaks.
#[test]
fn not_to_be_talked_over_the_microphone_waits() {
    let (mut app, _voice, _output) = speech_app("speech-talk-off");
    let model = app.voice.prefs.model();
    let store = app.voice.store.clone().unwrap();
    std::fs::create_dir_all(store.dir()).unwrap();
    std::fs::write(store.path(model), b"a model").unwrap();
    app.voice.open_mic = talking_mic;
    app.ask_view = AskView::Compact;
    let _ = app.update(Message::Voice(VoiceMsg::SetTalkOver(false)));
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(!CANCELLED.with(|c| c.get()));
    asked(&mut app, 1, true);
    delta(&mut app, 1, "The total adds every price.");
    assert_eq!(app.voice.phase, VoicePhase::Idle, "waits for Clew");
}

/// Not to be talked over, Clew waits for what the reader was saying as it
/// began; once it is said, the microphone waits for Clew — closed, Clew
/// heard through it as it is, with nothing taken out.
#[test]
fn not_to_be_talked_over_the_microphone_waits_once_the_reader_has_said_it() {
    let (mut app, _voice, _output) = speech_app("speech-talk-off-said");
    let model = app.voice.prefs.model();
    let store = app.voice.store.clone().unwrap();
    std::fs::create_dir_all(store.dir()).unwrap();
    std::fs::write(store.path(model), b"a model").unwrap();
    app.voice.open_mic = talking_mic;
    app.voice.transcriber = Arc::new(Hears("the total adds every price".into()));
    app.ask_view = AskView::Compact;
    let _ = app.update(Message::Voice(VoiceMsg::SetTalkOver(false)));
    TALK.with(|t| t.set(None));
    OVER.with(|o| o.set(None));
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    // The reader is talking as Clew begins: it is held for them.
    talk(Some(0.1));
    asked(&mut app, 1, true);
    delta(
        &mut app,
        1,
        "The total adds every price. Then the discount is taken off.",
    );
    voice_tick(&mut app);
    assert!(app.voice.speech.held(), "{:?}", app.voice.phase);
    talk(Some(crate::app::voice::END_SILENCE + 0.1));
    voice_tick(&mut app);
    assert!(app.voice.speech.is_speaking(), "it goes on");
    assert_eq!(app.voice.phase, VoicePhase::Idle, "the microphone waits");
}

/// Words said over Clew are the reader's but for a few nearly all Clew's
/// own; anything short is the reader's, whatever Clew said.
#[test]
fn what_is_said_over_clew_is_told_from_its_echo() {
    use crate::app::voice::said_over;
    let said = vec!["The total adds every price.".to_string()];
    assert!(said_over("stop", &said), "short: the reader's");
    // Short, though Clew said it too: still the reader's.
    let stop = vec!["You can stop the server first.".to_string()];
    assert!(said_over("stop", &stop));
    assert!(said_over("stop the", &stop));
    assert!(!said_over("you can stop the server", &stop));
    assert!(said_over("wait wait", &said));
    assert!(!said_over("The total adds every", &said), "Clew's own");
    assert!(said_over("open the cart file please", &said));
    assert!(!said_over("", &said), "nothing said");
    assert!(!said_over("…", &said), "no words");
    // Without spaces: each character a word.
    let chinese = vec!["总价把每个价格加起来。".to_string()];
    assert!(!said_over("每个价格加起来", &chinese));
    assert!(said_over("打开购物车文件", &chinese));
}

/// What the system's output was given to play: how many seconds, and
/// how loud.
#[cfg(unix)]
#[derive(Default)]
struct Heard {
    seconds: f64,
    squares: f64,
    samples: u64,
}

/// The system's output, passed through, counting what it is given.
#[cfg(unix)]
struct Counted(Box<dyn Playing>, Arc<Mutex<Heard>>);

#[cfg(unix)]
impl Playing for Counted {
    fn play(&self, samples: &[f32], rate: u32) {
        {
            let mut heard = self.1.lock().unwrap();
            heard.seconds += samples.len() as f64 / f64::from(rate.max(1));
            heard.squares += samples.iter().map(|s| f64::from(s * s)).sum::<f64>();
            heard.samples += samples.len() as u64;
        }
        self.0.play(samples, rate);
    }
    fn rate(&self) -> u32 {
        self.0.rate()
    }
    fn queued_seconds(&self) -> f32 {
        self.0.queued_seconds()
    }
    fn played(&self) -> u64 {
        self.0.played()
    }
    fn take_rest(&self) -> (Vec<f32>, u32) {
        self.0.take_rest()
    }
    fn idle(&self) -> bool {
        self.0.idle()
    }
    fn level(&self) -> f32 {
        self.0.level()
    }
    fn error(&self) -> Option<String> {
        self.0.error()
    }
    fn pause(&self) {
        self.0.pause();
    }
    fn resume(&self) {
        self.0.resume();
    }
}

/// The app reading an answer aloud as it does on the reader's computer —
/// neither a test's voice nor its speaker: `clew-speak` found as Clew finds
/// it (beside it, or on PATH), the voice in `CLEW_SPEAK_MODEL` — Supertonic 3,
/// or the one `CLEW_SPEAK_VOICE` names, as clew-voice's own test takes
/// them — and the system's default audio output. An answer to a question
/// said aloud is read through to its end — both its sentences given to the
/// output, as speech, not silence — and nothing is said to keep it from
/// being heard; what the output played is for whatever listens to it to
/// hear — a person, or a recording of the output. Without
/// `CLEW_SPEAK_MODEL`, it says so and passes.
#[cfg(unix)]
#[test]
#[ignore = "needs clew-speak on PATH, CLEW_SPEAK_MODEL and an audio output"]
fn a_real_answer_is_read_aloud() {
    let Some(from) = std::env::var_os("CLEW_SPEAK_MODEL") else {
        eprintln!("skipped: CLEW_SPEAK_MODEL names no voice's folder");
        return;
    };
    let from = std::path::PathBuf::from(from);
    let mut app = scanned_app("speech-real");
    let dir = test_dir("speech-real-models");
    let _ = std::fs::remove_dir_all(&dir);
    let store = clew_voice::models::Store::new(dir.clone());
    app.voice.store = Some(store.clone());
    app.voice.prefs = VoicePrefs::default();
    let model = std::env::var("CLEW_SPEAK_VOICE").map_or(&speech::VOICE_MODELS[0], |id| {
        speech::find(&id).expect("CLEW_SPEAK_VOICE names a voice")
    });
    for file in model.files {
        let to = speech::path(&store, model, file);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        // A file, as a download leaves it: a link is not taken for one.
        let real = from.join(file.path).canonicalize().unwrap();
        if std::fs::hard_link(&real, &to).is_err() {
            std::fs::copy(&real, &to).unwrap();
        }
    }
    let heard = Arc::new(Mutex::new(Heard::default()));
    let system = app.voice.speech.open_output.clone();
    app.voice.speech.open_output = Arc::new({
        let heard = heard.clone();
        move || system().map(|out| Box::new(Counted(out, heard.clone())) as Box<dyn Playing>)
    });
    asked(&mut app, 1, true);
    delta(
        &mut app,
        1,
        "The total adds every price. Then it rounds the sum to whole cents.",
    );
    ended(&mut app, 1, StreamOutcome::Done);
    let started = std::time::Instant::now();
    let mut spoke = false;
    while started.elapsed() < std::time::Duration::from_secs(60) {
        spoke |= app.voice.speech.is_speaking();
        // Done — or kept from being heard, which will not change.
        if (spoke && !app.voice.speech.is_speaking()) || app.voice.speech.blocked.is_some() {
            break;
        }
        let task = app.update(Message::Voice(VoiceMsg::SpeakTick));
        settle(&mut app, task);
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!(app.voice.speech.blocked, None, "{}", app.status);
    assert!(spoke, "{}", app.status);
    assert!(!app.voice.speech.is_speaking(), "read through");
    // Both sentences made, and played: thirteen words, some seconds of
    // them, as speech.
    let made = app.voice.speech.said_lately();
    for sentence in [
        "The total adds every price.",
        "Then it rounds the sum to whole cents.",
    ] {
        assert!(
            made.iter().any(|m| m == sentence),
            "{sentence:?} in {made:?}"
        );
    }
    let heard = heard.lock().unwrap();
    let rms = (heard.squares / heard.samples.max(1) as f64).sqrt();
    assert!(heard.seconds > 2.5, "{:.2} s played", heard.seconds);
    assert!(rms > 0.01, "speech, not silence: rms {rms:.4}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// What the microphone may hear back of Clew's own voice is what was
/// played lately: the sentence playing, however many are made ahead of it
/// — not those still wholly to be played. Once played, a sentence is
/// forgotten only when ten seconds were played since.
#[test]
fn what_was_played_lately_may_be_heard_back() {
    const WORDS: [&str; 10] = [
        "alpha", "bravo", "charlie", "delta", "echo", "foxtrot", "golf", "hotel", "india", "juliet",
    ];
    let (mut app, voice, output) = speech_app("speech-said-lately");
    // Fifteen seconds yet to play, less than is made ahead: all ten
    // sentences, 1.6 seconds each, are made — the first playing, the rest
    // still to be played.
    output.lock().unwrap().queued = 15.0;
    asked(&mut app, 1, true);
    let ahead: Vec<String> = WORDS
        .iter()
        .map(|w| format!("The word is {w}, and it is said here once more so that it lasts long."))
        .collect();
    delta(&mut app, 1, &ahead.join(" "));
    ended(&mut app, 1, StreamOutcome::Done);
    assert_eq!(voice.texts(), ahead);
    assert_eq!(app.voice.speech.said_lately(), ahead[..1]);
    // The second playing too.
    output.lock().unwrap().queued = 14.0;
    assert_eq!(app.voice.speech.said_lately(), ahead[..2]);
    output.lock().unwrap().queued = 0.0;
    all_played(&mut app, &output);
    // Nothing yet to play: thirty half-second sentences, each played as it
    // is made. Kept are the last and the twenty before it, ten seconds of
    // them.
    asked(&mut app, 2, true);
    let played: Vec<String> = (0..30)
        .map(|n| format!("Now it is {} {}.", WORDS[n % 10], WORDS[n / 10]))
        .collect();
    delta(&mut app, 2, &played.join(" "));
    ended(&mut app, 2, StreamOutcome::Done);
    assert_eq!(app.voice.speech.said_lately(), played[9..]);
}

/// What Clew may have been heard saying over a moment — as a call was
/// said — is what it was heard saying in it: not what it said before,
/// however little it has said since, nor what is still all to play.
#[test]
fn what_was_heard_over_a_moment_is_what_was_said_in_it() {
    let (mut app, _voice, output) = speech_app("speech-said-within");
    let speech = &mut app.voice.speech;
    for (sentence, ago) in [
        ("A minute ago.", 60),
        ("Three seconds ago.", 3),
        ("A second ago.", 1),
    ] {
        speech.said_lasting_for_test(sentence, 2.0);
        speech.last_heard_for_test(std::time::Duration::from_secs(ago));
    }
    let within = |speech: &crate::app::speech::Speech, s| {
        speech.said_within(std::time::Duration::from_secs(s))
    };
    assert!(within(speech, 0).is_empty());
    assert_eq!(within(speech, 1), ["A second ago."]);
    assert_eq!(within(speech, 3), ["Three seconds ago.", "A second ago."]);
    assert_eq!(within(speech, 600).len(), 3);
    // A new sentence queued, none of it played yet, Clew looked at as it
    // plays: the last heard keeps when it was.
    speech.speak_for_test(Box::new(Output(output.clone())), 0.3);
    output.lock().unwrap().queued = 2.0;
    output.lock().unwrap().idle = false;
    speech.said_lasting_for_test("Not played yet.", 2.0);
    let task = app.update(Message::Voice(VoiceMsg::SpeakTick));
    settle(&mut app, task);
    let speech = &mut app.voice.speech;
    assert!(within(speech, 0).is_empty());
    assert_eq!(within(speech, 1), ["A second ago."]);
    // Half of it played, and the next queued: it is heard now — marked so
    // as Clew is looked at, playing.
    output.lock().unwrap().queued = 3.0;
    speech.said_lasting_for_test("Still to play.", 2.0);
    let task = app.update(Message::Voice(VoiceMsg::SpeakTick));
    settle(&mut app, task);
    let speech = &app.voice.speech;
    assert_eq!(within(speech, 0), ["Not played yet."]);
}

/// The speaker stopping, and no other opening in its place: what was left
/// to play was never heard, and is not taken for Clew's words heard back.
#[test]
fn what_a_failed_speaker_never_played_is_not_heard_back() {
    const WORDS: [&str; 4] = ["alpha", "bravo", "charlie", "delta"];
    let (mut app, voice, output) = speech_app("speech-said-failed");
    output.lock().unwrap().queued = 6.0;
    asked(&mut app, 1, true);
    let ahead: Vec<String> = WORDS
        .iter()
        .map(|w| format!("The word is {w}, and it is said here once more so that it lasts long."))
        .collect();
    delta(&mut app, 1, &ahead.join(" "));
    ended(&mut app, 1, StreamOutcome::Done);
    assert_eq!(voice.texts(), ahead);
    // The second playing, half of it played — four seconds left to play,
    // as the speaker gives them back — when it plays no more, and no other
    // opens.
    {
        let mut o = output.lock().unwrap();
        o.queued = 4.0;
        o.rest = vec![0.0; 4_000];
        o.error = Some("the speaker failed".into());
        o.absent = true;
    }
    for _ in 0..2 {
        let task = app.update(Message::Voice(VoiceMsg::SpeakTick));
        settle(&mut app, task);
        std::thread::sleep(std::time::Duration::from_millis(80));
    }
    assert!(!app.voice.speech.is_speaking(), "{}", app.status);
    assert_eq!(app.voice.speech.said_lately(), ahead[..2]);
}

/// Clew stopped with sentences made ahead still to play: they were never
/// heard, and are not taken for its words heard back — nor what was not
/// played of the one cut off.
#[test]
fn what_clew_never_played_is_not_heard_back() {
    const WORDS: [&str; 4] = ["alpha", "bravo", "charlie", "delta"];
    let (mut app, voice, output) = speech_app("speech-said-stopped");
    output.lock().unwrap().queued = 6.0;
    asked(&mut app, 1, true);
    let ahead: Vec<String> = WORDS
        .iter()
        .map(|w| format!("The word is {w}, and it is said here once more so that it lasts long."))
        .collect();
    delta(&mut app, 1, &ahead.join(" "));
    ended(&mut app, 1, StreamOutcome::Done);
    assert_eq!(voice.texts(), ahead);
    // The second playing, half of it played.
    output.lock().unwrap().queued = 4.0;
    assert_eq!(app.voice.speech.said_lately(), ahead[..2]);
    app.stop_speaking();
    assert_eq!(app.voice.speech.said_lately(), ahead[..2]);
    assert_eq!(
        app.voice
            .speech
            .said_within(std::time::Duration::from_secs(60)),
        ahead[..2]
    );
}

/// A question whose answer will be read aloud has its voice loaded as it is
/// asked — loaded on the answer's first sentence, it held that sentence for
/// the seconds the model took (nine, measured) — and one that will not be
/// read loads nothing.
#[test]
fn a_question_read_aloud_loads_its_voice_as_it_is_asked() {
    let (mut app, voice, _output) = speech_app("speech-warm");
    let warmed = |voice: &Voice| -> Vec<&'static str> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while voice.warmed.lock().unwrap().is_empty() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        voice.warmed.lock().unwrap().clone()
    };
    app.voice.prefs.read_aloud = ReadAloud::Spoken;
    app.warm_voice_for_question(false);
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert!(
        voice.warmed.lock().unwrap().is_empty(),
        "typed: not read aloud"
    );
    app.warm_voice_for_question(true);
    assert_eq!(warmed(&voice), ["supertonic-3"]);
    voice.warmed.lock().unwrap().clear();
    app.voice.prefs.read_aloud = ReadAloud::Always;
    app.warm_voice_for_question(false);
    assert_eq!(
        warmed(&voice),
        ["supertonic-3"],
        "every answer read: typed too"
    );
    voice.warmed.lock().unwrap().clear();
    app.voice.prefs.read_aloud = ReadAloud::Never;
    app.warm_voice_for_question(true);
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert!(voice.warmed.lock().unwrap().is_empty(), "none read");
}
