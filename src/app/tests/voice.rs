//! Voice (`app::voice`): the voice key, listening — on a test's microphone,
//! which hears what the test says it hears — the words read as one of the
//! window's commands or as a question for Ask, and the speech models.

use super::*;
use crate::app::voice::{
    END_SILENCE, HeardOutcome, Listening, NO_SPEECH_TIMEOUT, Transcriber, VoicePhase, VoicePrefs,
};
use clew_voice::capture::Recording;
use clew_voice::whisper::Options;
use std::cell::RefCell;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

/// What the test's microphone reports, shared with the test.
#[derive(Default)]
struct MicScript {
    level: f32,
    silence: Option<f32>,
    full: bool,
    error: Option<String>,
    stopped: bool,
    /// How often what was heard was handed over, the microphone kept open.
    taken: usize,
    /// The rate it hears at; 16 kHz unless a test says otherwise.
    rate: u32,
    /// How many microphones were opened on it.
    opened: usize,
    /// What it hears is said softly: −63 dBFS, too soft for listening.
    soft: bool,
}

struct FakeMic(Arc<Mutex<MicScript>>);

/// The script, even after a test failed holding it: the microphone is
/// still closed as the test unwinds, and a second panic would end every
/// test at once, saying nothing of which failed.
fn script(script: &Mutex<MicScript>) -> std::sync::MutexGuard<'_, MicScript> {
    script.lock().unwrap_or_else(|e| e.into_inner())
}

impl Listening for FakeMic {
    fn level(&self) -> f32 {
        script(&self.0).level
    }
    fn silence_after_speech(&self) -> Option<f32> {
        script(&self.0).silence
    }
    fn speech_over(&self) -> Option<f32> {
        script(&self.0).silence.map(|_| 0.0)
    }
    fn recent(&self, _seconds: f32) -> (Vec<f32>, u32) {
        (spoken(), 16_000)
    }
    fn full(&self) -> bool {
        script(&self.0).full
    }
    fn error(&self) -> Option<String> {
        script(&self.0).error.clone()
    }
    fn take(&mut self) -> Recording {
        let mut script = script(&self.0);
        script.taken += 1;
        let gain = if script.soft { 0.01 } else { 1.0 };
        Recording {
            samples: spoken().into_iter().map(|s| s * gain).collect(),
            rate: if script.rate == 0 {
                16_000
            } else {
                script.rate
            },
        }
    }
    fn stop(self: Box<Self>) -> Recording {
        let mut script = script(&self.0);
        script.stopped = true;
        Recording {
            samples: spoken(),
            rate: if script.rate == 0 {
                16_000
            } else {
                script.rate
            },
        }
    }
}

thread_local! {
    /// The microphone the next listen opens; none: there is no microphone.
    static MIC: RefCell<Option<Arc<Mutex<MicScript>>>> = const { RefCell::new(None) };
}

fn fake_mic(_max_seconds: u32, _cancel_echo: bool) -> Result<Box<dyn Listening>, String> {
    MIC.with(|m| m.borrow().clone())
        .map(|script| {
            self::script(&script).opened += 1;
            Box::new(FakeMic(script)) as Box<dyn Listening>
        })
        .ok_or_else(|| "no microphone is available".to_string())
}

/// A second of something like a voice after a second of quiet, at 16 kHz.
fn spoken() -> Vec<f32> {
    (0..32_000)
        .map(|i| {
            if i < 16_000 {
                0.0
            } else {
                let t = i as f32 / 16_000.0;
                0.1 * (2.0 * std::f32::consts::PI * 180.0 * t).sin()
            }
        })
        .collect()
}

/// A recognizer that hears `words`, whatever was said, and keeps what it
/// was given.
struct Hears {
    words: String,
    hints: Mutex<Vec<String>>,
    heard_audio: Mutex<usize>,
    /// The model file it was last asked to hear with.
    model: Mutex<Option<PathBuf>>,
}

impl Transcriber for Hears {
    fn transcribe(
        &self,
        model: &Path,
        audio: &[f32],
        options: &Options,
        cancel: &AtomicBool,
    ) -> Result<String, String> {
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            return Err("cancelled".into());
        }
        *self.model.lock().unwrap() = Some(model.to_path_buf());
        self.hints.lock().unwrap().push(options.hint.clone());
        *self.heard_audio.lock().unwrap() = audio.len();
        Ok(self.words.clone())
    }
}

/// A recognizer that hears each of its words in turn.
struct InTurn(Mutex<std::collections::VecDeque<String>>);

impl Transcriber for InTurn {
    fn transcribe(
        &self,
        _model: &Path,
        _audio: &[f32],
        _options: &Options,
        _cancel: &AtomicBool,
    ) -> Result<String, String> {
        Ok(self.0.lock().unwrap().pop_front().unwrap_or_default())
    }
}

/// An app with a project open, a model "downloaded", the test's microphone,
/// and a recognizer that hears `words`.
fn voice_app(tag: &str, words: &str) -> (App, Arc<Mutex<MicScript>>, Arc<Hears>) {
    let mut app = scanned_app(tag);
    let store = own_store(&mut app, tag);
    let model = app.voice.prefs.model();
    std::fs::create_dir_all(store.dir()).unwrap();
    std::fs::write(store.path(model), b"a model").unwrap();
    let script = Arc::new(Mutex::new(MicScript::default()));
    MIC.with(|m| *m.borrow_mut() = Some(script.clone()));
    app.voice.open_mic = fake_mic;
    let hears = Arc::new(Hears {
        words: words.into(),
        hints: Mutex::new(Vec::new()),
        heard_audio: Mutex::new(0),
        model: Mutex::new(None),
    });
    app.voice.transcriber = hears.clone();
    (app, script, hears)
}

/// A models folder of the test's own — the data directory is shared — and
/// the settings as they start out.
fn own_store(app: &mut App, tag: &str) -> clew_voice::models::Store {
    let dir = test_dir(&format!("{tag}-models"));
    let _ = std::fs::remove_dir_all(&dir);
    let store = clew_voice::models::Store::new(dir);
    app.voice.store = Some(store.clone());
    app.voice.prefs = VoicePrefs::default();
    store
}

/// Turn the microphone on, hear a pause after speech, and feed back what
/// was heard — worked out out of sight, the microphone listening on.
fn say(app: &mut App, script: &Arc<Mutex<MicScript>>) {
    app.voice.reset_for_test();
    script.lock().unwrap().silence = None;
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(app.voice.is_listening(), "{}", app.status);
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    assert!(app.voice.transcribing(), "what was said is worked out");
    assert!(script.lock().unwrap().taken > 0, "what was heard was taken");
    assert!(app.voice.is_listening(), "and the microphone listens on");
    assert!(!script.lock().unwrap().stopped, "the same one, kept open");
    // The microphone open afresh has heard nothing yet.
    script.lock().unwrap().silence = None;
    for message in run_task(task) {
        let _ = app.update(message);
    }
    assert!(!app.voice.transcribing());
}

#[test]
fn a_command_heard_runs_as_the_palette_runs_it() {
    let (mut app, script, hears) = voice_app("voice-command", "Open the call graph.");
    say(&mut app, &script);
    assert!(app.voice.is_listening(), "it listens on for the next");
    assert_eq!(app.proj.overlay, Some(Overlay::ProjectCalls));
    assert_eq!(
        app.voice.heard.as_ref().map(|h| &h.outcome),
        Some(&HeardOutcome::Ran("Call Graph".into()))
    );
    assert!(app.status.contains("Call Graph"), "{}", app.status);
    // Whisper was told the window's command names, to spell them so, and
    // given the speech without the quiet before it.
    let hints = hears.hints.lock().unwrap();
    assert!(hints[0].contains("call graph"), "{}", hints[0]);
    assert!(!hints[0].contains('…'));
    // What whisper is given of it, too: the settings' choices, listed
    // last, were all it kept, and the command names never reached it.
    let kept = clew_voice::whisper::hint(&hints[0]);
    assert!(kept.contains("call graph"), "{kept}");
    assert!(!kept.contains("voice language"), "{kept}");
    // In lower case, but for capitals ("HEAD"), and ended as a sentence:
    // whisper writes in the style of its hint.
    assert!(kept.contains("diff with last commit"), "{kept}");
    assert_eq!(crate::app::voice::hint_case("Diff vs HEAD"), "diff vs HEAD");
    assert!(kept.ends_with("Clew."), "{kept}");
    let audio = *hears.heard_audio.lock().unwrap();
    assert!(audio < spoken().len(), "trimmed: {audio}");
    assert!(
        app.palette_recent
            .first()
            .is_some_and(|t| *t == crate::app::palette::Recent::Titled("Call Graph".into()))
    );
}

/// A command renamed is still heard by the name it had: "show the stats"
/// opens Code Statistics.
#[test]
fn a_command_is_heard_by_the_name_it_had() {
    let (mut app, script, _) = voice_app("voice-former-name", "Show the stats.");
    say(&mut app, &script);
    assert!(app.proj.stats.showing);
    assert_eq!(
        app.voice.heard.as_ref().map(|h| &h.outcome),
        Some(&HeardOutcome::Ran("Code Statistics".into()))
    );
}

/// Two plugins' commands named alike, said without either's id: neither
/// runs, nothing else is made of the words, and the status says which to
/// say.
#[test]
fn commands_named_alike_are_asked_which() {
    let (mut app, script, _) = voice_app("voice-alike", "Word count, count words.");
    let (mut acme, mut beta) = (
        crate::app::tests::installed_plugin(true),
        crate::app::tests::installed_plugin(true),
    );
    acme.id = "acme-wc".into();
    beta.id = "beta-wc".into();
    app.plugins.installed = vec![acme, beta];
    say(&mut app, &script);
    assert_eq!(
        app.status,
        "More than one command has that name. Say which: “Word count: Count words (acme-wc)” or “Word count: Count words (beta-wc)”"
    );
    assert!(
        matches!(
            app.voice.heard.as_ref().map(|h| &h.outcome),
            Some(HeardOutcome::Failed(_))
        ),
        "{:?}",
        app.voice.heard
    );
}

/// A plugin's command named as the voice key's own "Talk": "talk" said is
/// still Clew's — never run by voice — and not the plugin's in its place;
/// said with its id, it is the plugin's.
#[test]
fn a_plugin_named_as_the_voice_key_is_not_run_for_it() {
    let (mut app, script, _) = voice_app("voice-talk-plugin", "");
    app.voice.transcriber = Arc::new(InTurn(Mutex::new(
        ["Talk.", "Talk, talker."].map(String::from).into(),
    )));
    let mut talk = crate::app::tests::installed_plugin(true);
    talk.id = "talker".into();
    talk.manifest.plugin.name = "Talk".into();
    talk.manifest.commands[0].title = "Talk".into();
    app.plugins.installed = vec![talk];
    let titles: Vec<String> = app
        .palette_commands()
        .into_iter()
        .map(|c| c.title)
        .collect();
    assert!(titles.iter().any(|t| t == "Talk (talker)"), "{titles:?}");
    say(&mut app, &script);
    assert!(
        !matches!(
            app.voice.heard.as_ref().map(|h| &h.outcome),
            Some(HeardOutcome::Ran(_) | HeardOutcome::Confirm(_))
        ),
        "{:?}",
        app.voice.heard
    );
    say(&mut app, &script);
    assert_eq!(
        app.voice.heard.as_ref().map(|h| &h.outcome),
        Some(&HeardOutcome::Ran("Talk (talker)".into()))
    );
}

/// A command that costs something waits for a yes — listened for, the
/// microphone on; Esc is a no, and the microphone listens on.
#[test]
fn a_costly_command_asks_first() {
    let (mut app, script, _) = voice_app("voice-costly", "explain all");
    say(&mut app, &script);
    assert_eq!(
        app.voice.confirm.as_ref().map(|w| w.said()),
        Some("Explain All")
    );
    assert!(!app.settings.open, "nothing ran yet");
    assert!(app.voice.is_listening(), "for the yes");
    assert!(app.status.contains("Explain All?"), "{}", app.status);
    assert!(app.voice.takes_esc());
    // Esc: no.
    let _ = app.update(key_press(
        keyboard::Key::Named(keyboard::key::Named::Escape),
        keyboard::Modifiers::empty(),
    ));
    assert!(app.voice.confirm.is_none());
    assert!(!app.settings.open);
    assert_eq!(app.status, "Didn't run Explain All");
    assert!(
        app.voice.is_listening(),
        "Esc is no to it, not to listening"
    );
    assert!(!app.voice.takes_esc(), "Esc is the window's again");
    // Again, and yes: it runs (with no key to pay for it, Settings asks
    // for one).
    say(&mut app, &script);
    assert_eq!(
        app.voice.confirm.as_ref().map(|w| w.said()),
        Some("Explain All")
    );
    let _ = app.update(Message::Voice(VoiceMsg::Confirm));
    assert!(app.voice.confirm.is_none());
    assert!(app.settings.open, "the pass asked for a key");
    assert_eq!(
        app.voice.heard.as_ref().map(|h| &h.outcome),
        Some(&HeardOutcome::Ran("Explain All".into()))
    );
}

/// What names no command goes to Ask, asked at once — here with no model
/// to ask, so it waits in the input, said why. Asked so, it does not open
/// the card over the code.
#[test]
fn a_question_heard_goes_to_ask() {
    let (mut app, script, _) = voice_app("voice-question", "where is the origin defined");
    say(&mut app, &script);
    assert!(!app.ask_view.is_open(), "{:?}", app.ask_view);
    assert_eq!(app.proj.ask_input, "where is the origin defined");
    assert!(!app.status.starts_with("Asking"), "{}", app.status);
    assert_eq!(
        app.voice.heard.as_ref().map(|h| &h.outcome),
        Some(&HeardOutcome::Asked)
    );
    // What waits in the input was said, and its turn will say so; typing
    // in it makes it the reader's own words.
    assert!(app.proj.ask_spoken, "the input holds what was said");
    let typed = format!("{} Briefly.", app.proj.ask_input);
    let _ = app.update(Message::Ask(AskMsg::InputChanged(typed)));
    assert!(!app.proj.ask_spoken, "typed over, it is typed");
}

/// "Stop" said with nothing on screen named by it is not a question for
/// Ask: an answer being written stops — only it, what was asked after it
/// still to be asked — and with nothing being said or written, the status
/// line says Clew is not speaking. A command that asked first takes it as
/// a "no" — "Okay, stop" too, though it opens with a yes.
#[test]
fn stop_said_is_never_asked() {
    for (tag, writing, view) in [
        ("voice-stop-nothing", false, AskView::Hidden),
        ("voice-stop-writing", true, AskView::Hidden),
        // Ask's own Stop on screen: not pressed by it, which would hold
        // what was asked after the answer.
        ("voice-stop-writing-open", true, AskView::Compact),
    ] {
        let (mut app, script, _) = voice_app(tag, "Okay, stop.");
        app.proj.asking = writing;
        app.ask_view = view;
        // Asked after the answer being written: asked once it has stopped,
        // not held out of sight.
        let next = ("why that file?".to_string(), true);
        if writing {
            app.proj.ask_queue.push(next.clone());
        }
        say(&mut app, &script);
        assert!(app.proj.ask_turns.is_empty(), "{tag}: asked");
        assert_eq!(app.proj.ask_input, "", "{tag}");
        assert!(
            !app.proj.asking,
            "{tag}: the answer being written not stopped"
        );
        if writing {
            // Asked at once — here with no model to ask it, so it waits at
            // the head of the queue, held, the status line saying why.
            assert_eq!(app.proj.ask_queue, vec![next], "{tag}: queued");
            assert_eq!(app.status, "Add an API key in Settings", "{tag}");
        } else {
            assert!(app.proj.ask_queue.is_empty(), "{tag}: queued");
            assert!(!app.proj.ask_queue_held, "{tag}");
            assert_eq!(app.status, "Clew isn't speaking", "{tag}");
        }
    }
    for said in ["Stop.", "Okay, stop."] {
        let (mut app, script, _) = voice_app("voice-stop-asked", said);
        app.voice.confirm = Some(crate::app::voice::Waiting::Command("Settings".into()));
        say(&mut app, &script);
        assert!(app.voice.confirm.is_none(), "{said}: still asked");
        assert!(!app.settings.open, "{said}: run");
        assert_eq!(app.status, "Didn't run Settings", "{said}");
    }
}

/// "Stop" said, Clew silent, as the agent writing an answer asks the
/// reader something — "okay, stop" too, though it opens with a yes: its
/// question stays, unanswered — Ask's own Stop, on screen, is not pressed
/// by it — and Ask comes back for it, the status line saying it waits. An
/// answer the agent names "Stop" is that answer, the card put away or not.
#[test]
fn stop_said_keeps_the_agents_question() {
    use crate::app::model::{Approval, ApprovalKey, ApprovalOption};
    for (tag, view) in [
        ("voice-stop-question-open", AskView::Compact),
        ("voice-stop-question-away", AskView::Hidden),
    ] {
        let (mut app, script, _) = voice_app(tag, "Okay, stop.");
        app.proj.asking = true;
        app.proj.ask_turns.push(crate::app::model::AskTurn {
            stream: 3,
            question: "tidy the imports".into(),
            streaming: true,
            ..Default::default()
        });
        app.proj.ask_turns[0].extras.approvals.push(Approval {
            key: ApprovalKey::Mcp { call: 1 },
            mark: None,
            title: "files wants to write".into(),
            detail: String::new(),
            options: vec![ApprovalOption {
                id: "allow".into(),
                label: "Allow".into(),
                allows: true,
                always: false,
            }],
        });
        app.ask_view = view;
        assert!(app.first_approval().is_some(), "{tag}");
        say(&mut app, &script);
        assert!(app.proj.asking, "{tag}: the answer stopped");
        assert!(app.first_approval().is_some(), "{tag}: its question lost");
        assert!(!app.proj.ask_queue_held, "{tag}: Ask's Stop pressed");
        assert!(app.ask_view.is_open(), "{tag}: Ask not brought back");
        assert_eq!(
            app.status, "The agent is waiting for your answer in the Ask panel",
            "{tag}"
        );
    }
    // An answer the agent names "Stop": that answer — given with its card
    // in view, brought into view with it put away — not a word that stops
    // Clew, nor the debugger's Stop of a program paused.
    for (tag, view) in [
        ("voice-stop-the-answer-open", AskView::Compact),
        ("voice-stop-the-answer-away", AskView::Hidden),
    ] {
        let (mut app, script, _) = voice_app(tag, "Stop.");
        app.proj.asking = true;
        app.proj.ask_turns.push(crate::app::model::AskTurn {
            stream: 3,
            question: "tidy the imports".into(),
            streaming: true,
            ..Default::default()
        });
        let option = |id: &str, label: &str, allows: bool| ApprovalOption {
            id: id.into(),
            label: label.into(),
            allows,
            always: false,
        };
        app.proj.ask_turns[0].extras.approvals.push(Approval {
            key: ApprovalKey::Mcp { call: 1 },
            mark: None,
            title: "files wants to write".into(),
            detail: String::new(),
            options: vec![
                option("allow", "Allow", true),
                option("halt", "Stop", false),
            ],
        });
        app.ask_view = view;
        app.debug.session = Some(paused_program());
        say(&mut app, &script);
        assert!(app.ask_view.is_open(), "{tag}: its question not shown");
        assert!(app.proj.asking, "{tag}: the answer being written stopped");
        assert!(app.voice.confirm.is_none(), "{tag}: {}", app.status);
        if view == AskView::Compact {
            assert!(app.first_approval().is_none(), "{tag}: not answered");
        } else {
            assert!(app.first_approval().is_some(), "{tag}: answered unseen");
            assert_eq!(
                app.status,
                crate::i18n::lookup(crate::app::onscreen::TOO_SOON),
                "{tag}: not held for its question"
            );
        }
    }
    // Ask's own Stop is pressed by its name said as a button's is.
    let (mut app, script, _) = voice_app("voice-press-stop", "Press Stop.");
    app.proj.asking = true;
    app.ask_view = AskView::Compact;
    say(&mut app, &script);
    assert!(!app.proj.asking, "the answer not stopped");
    assert!(app.proj.ask_queue_held, "not Ask's Stop");
}

/// A program paused in the debugger, as one stopped at a breakpoint is.
fn paused_program() -> DebugSession {
    DebugSession {
        client: None,
        status: DebugStatus::Stopped,
        exit_code: None,
        thread_id: Some(1),
        frames: Vec::new(),
        scopes: Vec::new(),
        watches: Vec::new(),
        output: Vec::new(),
        current: None,
        program: PathBuf::from("/bin/true"),
        args: Vec::new(),
        cwd: PathBuf::from("/"),
        addr: None,
        takes_input: false,
    }
}

/// An answer the agent's question offers, said by its name: that very
/// answer — not a command of its name ("Continue", the debugger's), nor
/// one the card's page in view names alike ("Stop (keep edits)" for
/// "Stop", on its next page): pressed in view, else held for it and its
/// page brought into view.
#[test]
fn an_answer_said_by_name_is_that_answer() {
    use crate::app::model::{Approval, ApprovalKey, ApprovalOption};
    let option = |id: &str, label: &str, allows: bool| ApprovalOption {
        id: id.into(),
        label: label.into(),
        allows,
        always: false,
    };
    let asking = |app: &mut App, options: Vec<ApprovalOption>| {
        app.proj.asking = true;
        app.proj.ask_turns.push(crate::app::model::AskTurn {
            stream: 3,
            question: "tidy the imports".into(),
            streaming: true,
            ..Default::default()
        });
        app.proj.ask_turns[0].extras.approvals.push(Approval {
            key: ApprovalKey::Mcp { call: 1 },
            mark: None,
            title: "files wants to write".into(),
            detail: String::new(),
            options,
        });
    };
    let too_soon = crate::i18n::lookup(crate::app::onscreen::TOO_SOON);
    // "Continue", a program paused: the agent's answer, not the debugger's.
    for (tag, view) in [
        ("voice-answer-continue-open", AskView::Compact),
        ("voice-answer-continue-away", AskView::Hidden),
    ] {
        let (mut app, script, _) = voice_app(tag, "Continue.");
        asking(
            &mut app,
            vec![
                option("allow", "Allow", true),
                option("go", "Continue", false),
            ],
        );
        app.debug.session = Some(paused_program());
        app.ask_view = view;
        say(&mut app, &script);
        assert_ne!(ran(&app), Some("Debug: Continue"), "{tag}: {}", app.status);
        assert!(app.ask_view.is_open(), "{tag}: its question not shown");
        if view == AskView::Compact {
            assert!(app.first_approval().is_none(), "{tag}: not answered");
            assert_eq!(ran(&app), Some("Continue"), "{tag}: another answer");
        } else {
            assert!(app.first_approval().is_some(), "{tag}: answered unseen");
            assert_eq!(app.status, too_soon, "{tag}");
        }
    }
    // The debugger's command by its full name still steps it.
    let (mut app, script, _) = voice_app("voice-debug-continue", "Debug continue.");
    asking(
        &mut app,
        vec![
            option("allow", "Allow", true),
            option("go", "Continue", false),
        ],
    );
    app.debug.session = Some(paused_program());
    app.ask_view = AskView::Compact;
    say(&mut app, &script);
    assert_eq!(ran(&app), Some("Debug: Continue"), "{}", app.status);
    assert!(app.first_approval().is_some(), "the agent answered");
    // Two answers named alike, one on each page: the one in view — on
    // the first page, or the second, turned to.
    for (word, page) in [("Stop", 0), ("Cancel", 0), ("Stop", 1), ("Cancel", 1)] {
        let (mut app, script, _) = voice_app("voice-answer-alike", &format!("{word}."));
        asking(
            &mut app,
            vec![
                option("allow", "Allow", true),
                option("keep", &format!("{word} (keep edits)"), false),
                option("reject", "Reject", false),
                option("skip", "Skip", false),
                option("revert", &format!("{word} (revert edits)"), false),
            ],
        );
        app.ask_view = AskView::Compact;
        app.asking.answers_page = Some((
            crate::app::model::Question::Approval {
                stream: 3,
                key: ApprovalKey::Mcp { call: 1 },
            },
            page,
        ));
        say(&mut app, &script);
        assert!(app.ask_view.is_open(), "{word} {page}: Ask put away");
        assert!(
            app.first_approval().is_none(),
            "{word} {page}: {}",
            app.status
        );
        let given = format!("{word} ({} edits)", ["keep", "revert"][page]);
        assert_eq!(ran(&app), Some(given.as_str()), "{word} {page}");
    }
    // "Stop" — or "Cancel", which closes things — on the card's second
    // page, the first showing "Stop (keep edits)": nothing pressed — the
    // page with it brought into view.
    for word in ["Stop", "Cancel"] {
        let (mut app, script, _) = voice_app("voice-answer-next-page", &format!("{word}."));
        asking(
            &mut app,
            vec![
                option("allow", "Allow", true),
                option("keep", &format!("{word} (keep edits)"), false),
                option("reject", "Reject", false),
                option("skip", "Skip", false),
                option("halt", word, false),
            ],
        );
        app.ask_view = AskView::Compact;
        say(&mut app, &script);
        assert!(
            app.first_approval().is_some(),
            "{word}: answered with another: {}",
            app.status
        );
        assert_eq!(app.status, too_soon, "{word}");
        assert_eq!(
            app.asking.answers_page.as_ref().map(|(_, page)| *page),
            Some(1),
            "{word}: its page not brought into view"
        );
    }
}

/// "Stop" said as an answer is written, a program paused in the debugger:
/// the answer stops — the debugger's Stop is not asked about. With no
/// answer being written, it is heard as any command is: the debugger's
/// Stop asks first.
#[test]
fn stop_said_stops_the_answer_before_the_debugger() {
    for (tag, writing) in [("voice-stop-over-debug", true), ("voice-stop-debug", false)] {
        let (mut app, script, _) = voice_app(tag, "Stop.");
        app.debug.session = Some(paused_program());
        app.proj.asking = writing;
        say(&mut app, &script);
        assert!(!app.proj.asking, "{tag}: the answer not stopped");
        let asked = app.voice.confirm.as_ref().map(|w| w.said().to_string());
        if writing {
            assert_eq!(asked, None, "{tag}: {}", app.status);
        } else {
            assert_eq!(
                asked.as_deref(),
                Some("Debug: Stop"),
                "{tag}: {}",
                app.status
            );
        }
    }
}

/// A question said aloud is asked without the card opening over the code
/// (someone finding their way by voice does not want it over what they
/// went to): it is answered where Ask is, and an answer that comes with the
/// card put away is marked on the pill until the card is opened.
#[test]
fn a_question_said_is_answered_without_opening_the_card() {
    let (mut app, script, _) = voice_app("voice-question-hidden", "where is the origin defined");
    app.llm_config_cache = Some(Some(unreachable_llm()));
    // Grounded on a pinned line, it is asked with no index.
    let root = app.proj.project.as_ref().unwrap().root.clone();
    app.proj.ask_pins.push(crate::app::model::AskPin {
        rel: "src/lib.rs".into(),
        file: root.join("src/lib.rs"),
        line: 1,
        code: "pub struct Point;".into(),
    });
    say(&mut app, &script);
    assert!(app.proj.asking, "asked: {}", app.status);
    assert!(!app.ask_view.is_open(), "{:?}", app.ask_view);
    assert!(!app.proj.ask_unread);
    // Its answer comes with the card put away: marked, until it is opened.
    app.proj.asking = false;
    app.proj.ask_turns.push(crate::app::model::AskTurn {
        stream: 7,
        question: "where is the origin defined".into(),
        spoken: true,
        streaming: true,
        ..Default::default()
    });
    let _ = app.on_ask_stream_ended(7, clew_protocol::StreamOutcome::Done);
    assert!(app.proj.ask_unread);
    let _ = app.update(Message::Ask(AskMsg::Open));
    assert!(app.ask_view.is_open());
    assert!(!app.proj.ask_unread, "read once the card is open");
    // Answered with the card open, nothing is marked.
    app.proj.ask_turns.push(crate::app::model::AskTurn {
        stream: 8,
        question: "and the end?".into(),
        streaming: true,
        ..Default::default()
    });
    let _ = app.on_ask_stream_ended(8, clew_protocol::StreamOutcome::Done);
    assert!(!app.proj.ask_unread);
}

/// Kept on, as "Hey, Clew" keeps it, the microphone listens until it is
/// turned off: a quiet that goes on is let go and listened past, not
/// reported as a microphone that hears nothing. Turned off before anything
/// is said, nothing comes of it; turned off while someone is heard, what
/// they said is still acted on.
#[test]
fn kept_on_the_microphone_listens_until_it_is_turned_off() {
    let (mut app, script, _) = voice_app("voice-mic-on", "open the call graph");
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(app.voice.mic_on);
    assert!(app.voice.is_listening(), "{}", app.status);
    assert_eq!(
        app.status,
        "Listening… say a command or a question, or “Bye, Clew” to stop"
    );
    // Nothing said for long: listened past, quietly, afresh.
    if let VoicePhase::Listening { since, .. } = &mut app.voice.phase {
        *since -= std::time::Duration::from_secs_f32(NO_SPEECH_TIMEOUT + 1.0);
    }
    let _ = app.update(Message::Voice(VoiceMsg::Tick));
    assert!(
        matches!(app.voice.phase, VoicePhase::Listening { since, .. }
            if since.elapsed().as_secs_f32() < NO_SPEECH_TIMEOUT),
        "{:?}",
        app.voice.phase
    );
    assert_eq!(
        app.status,
        "Listening… say a command or a question, or “Bye, Clew” to stop"
    );
    assert!(app.voice.heard.is_none(), "nothing said, nothing shown");
    // Esc, with no question waiting and Clew quiet, is not the
    // microphone's: it listens on.
    let _ = app.update(key_press(
        keyboard::Key::Named(keyboard::key::Named::Escape),
        keyboard::Modifiers::empty(),
    ));
    assert!(app.voice.is_listening());
    // Turned off before anything is said: nothing comes of it.
    app.voice.forget_last_press();
    script.lock().unwrap().stopped = false;
    let task = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(!app.voice.mic_on);
    assert_eq!(app.voice.phase, VoicePhase::Idle);
    assert!(script.lock().unwrap().stopped, "the microphone is closed");
    assert!(!app.voice.transcribing());
    assert_eq!(task.units(), 0);
    assert_eq!(app.status, "Stopped listening");
    // Turned off as someone is heard: the press ends what they say, as a
    // pause would, and it is acted on — the microphone stays off.
    app.voice.forget_last_press();
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    script.lock().unwrap().silence = Some(0.2);
    app.voice.forget_last_press();
    let task = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(!app.voice.mic_on);
    assert!(app.voice.transcribing());
    for message in run_task(task) {
        let _ = app.update(message);
    }
    assert_eq!(app.proj.overlay, Some(Overlay::ProjectCalls));
    assert_eq!(app.voice.phase, VoicePhase::Idle, "it stays off");
}

/// What is said does not turn the microphone off, with "Hey, Clew" off as
/// with it on: turned on, it listens — one thing said after another, a
/// long quiet too — until its button or the voice key is pressed again, or
/// "Bye, Clew" is said. (With "Hey, Clew" off it listened for one thing
/// said: a command run, the microphone was off, and the next one took
/// another press.)
#[test]
fn what_is_said_does_not_turn_the_microphone_off() {
    let (mut app, script, _) = voice_app("voice-mic-stays", "open the call graph");
    assert!(!app.voice.prefs.wake);
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(
        app.voice.mic_on && app.voice.is_listening(),
        "{}",
        app.status
    );
    assert_eq!(
        app.status,
        "Listening… say a command or a question, or “Bye, Clew” to stop"
    );
    // Nothing said for long: it listens on.
    if let VoicePhase::Listening { since, .. } = &mut app.voice.phase {
        *since -= std::time::Duration::from_secs_f32(NO_SPEECH_TIMEOUT + 1.0);
    }
    let _ = app.update(Message::Voice(VoiceMsg::Tick));
    assert!(app.voice.mic_on && app.voice.is_listening());
    // A command said, and done: it listens on, for the next.
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    assert!(app.voice.transcribing());
    assert!(app.voice.mic_on && app.voice.is_listening(), "ended by it");
    script.lock().unwrap().silence = None;
    for message in run_task(task) {
        let _ = app.update(message);
    }
    assert_eq!(app.proj.overlay, Some(Overlay::ProjectCalls));
    assert!(
        app.voice.mic_on && app.voice.is_listening(),
        "{}",
        app.status
    );
    assert!(!script.lock().unwrap().stopped, "the microphone was closed");
    // The next, with no press between.
    hears(&mut app, "close the call graph");
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    script.lock().unwrap().silence = None;
    for message in run_task(task) {
        let _ = app.update(message);
    }
    assert_eq!(app.proj.overlay, None, "{}", app.status);
    assert!(app.voice.mic_on && app.voice.is_listening());
    // "Bye, Clew" turns it off, called by its name or not.
    hears(&mut app, "Bye, Clew.");
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    script.lock().unwrap().silence = None;
    for message in run_task(task) {
        let _ = app.update(message);
    }
    assert!(!app.voice.mic_on, "{}", app.status);
    assert_eq!(app.voice.phase, VoicePhase::Idle);
    assert!(script.lock().unwrap().stopped, "the microphone is closed");

    // Smart Turn hearing a finished turn ends what is said as the pause
    // does without it, and no sooner — and the microphone listens on.
    let (mut app, script, judge) = judged_app("voice-mic-stays-turn", vec![Ok(0.9)], true);
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    let task = quiet_for(&mut app, &script, crate::app::turn::JUDGE_AFTER + 0.05);
    for message in run_task(task) {
        let _ = app.update(message);
    }
    assert_eq!(judge.asked.lock().unwrap().len(), 1, "Smart Turn was asked");
    let _ = quiet_for(&mut app, &script, END_SILENCE - 0.3);
    assert!(!transcribing(&app), "ended sooner than without the model");
    let _ = quiet_for(&mut app, &script, END_SILENCE + 0.01);
    assert!(transcribing(&app), "the turn ended it");
    assert!(app.voice.mic_on && app.voice.is_listening());
}

/// A command that waits for a yes waits with the microphone listening on,
/// the question on the status line; answered by hand — Esc, its Run
/// button — the microphone is left as it is.
#[test]
fn a_costly_command_said_waits_for_its_yes_the_microphone_on() {
    let (mut app, script, _) = voice_app("voice-costly-stays", "explain all");
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    let said = |app: &mut App| {
        script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
        let task = app.update(Message::Voice(VoiceMsg::Tick));
        script.lock().unwrap().silence = None;
        for message in run_task(task) {
            let _ = app.update(message);
        }
    };
    said(&mut app);
    assert_eq!(
        app.voice.confirm.as_ref().map(|w| w.said()),
        Some("Explain All")
    );
    assert!(app.voice.mic_on && app.voice.is_listening(), "for the yes");
    assert!(app.status.contains("Explain All?"), "{}", app.status);
    assert!(
        matches!(
            app.voice.heard.as_ref().map(|h| &h.outcome),
            Some(HeardOutcome::Confirm(_))
        ),
        "what was heard is still shown: {:?}",
        app.voice.heard
    );
    // Esc: no — and it listens on.
    let _ = app.update(key_press(
        keyboard::Key::Named(keyboard::key::Named::Escape),
        keyboard::Modifiers::empty(),
    ));
    assert!(app.voice.confirm.is_none());
    assert_eq!(app.status, "Didn't run Explain All");
    assert!(app.voice.mic_on && app.voice.is_listening());
    // Said again, and its Run button: it runs, and the microphone is on.
    said(&mut app);
    assert!(app.voice.confirm.is_some(), "{}", app.status);
    let _ = app.update(Message::Voice(VoiceMsg::Confirm));
    assert!(app.voice.confirm.is_none());
    assert!(app.settings.open, "the pass asked for a key");
    assert!(app.voice.mic_on && app.voice.is_listening());
    assert!(!script.lock().unwrap().stopped, "the microphone was closed");
}

/// What is said while what was said before is still being worked out
/// waits its turn: each is worked out, and acted on, in the order said —
/// none dropped for the next.
#[test]
fn what_is_said_is_worked_out_in_order() {
    let (mut app, script, _) = voice_app("voice-in-order", "");
    let heard = Arc::new(InTurn(Mutex::new(
        ["open the call graph", "where is the origin defined"]
            .map(String::from)
            .into(),
    )));
    app.voice.transcriber = heard.clone();
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let first = app.update(Message::Voice(VoiceMsg::Tick));
    assert!(app.voice.is_listening(), "listening on at once");
    // Said again before the first is worked out.
    let second = app.update(Message::Voice(VoiceMsg::Tick));
    assert_eq!(second.units(), 0, "it waits for the first");
    assert!(app.voice.is_listening());
    script.lock().unwrap().silence = None;
    for message in run_task(first) {
        for message in run_task(app.update(message)) {
            let _ = app.update(message);
        }
    }
    assert_eq!(app.proj.overlay, Some(Overlay::ProjectCalls), "the first");
    assert_eq!(
        app.proj.ask_input, "where is the origin defined",
        "then the next"
    );
    assert!(heard.0.lock().unwrap().is_empty());
    assert!(!app.voice.transcribing());
    assert!(app.voice.is_listening());
}

/// Nothing that could be read is let go without a word — no "didn't catch
/// that": the microphone listens on. A microphone that goes away turns it
/// off, saying why.
#[test]
fn silence_is_let_go_and_a_lost_microphone_says_so() {
    let (mut app, script, _) = voice_app("voice-empty", "");
    say(&mut app, &script);
    assert!(app.voice.is_listening());
    assert_eq!(app.voice.heard, None);
    assert_eq!(
        app.status,
        "Listening… say a command or a question, or “Bye, Clew” to stop"
    );
    assert!(app.proj.ask_input.is_empty());
    assert!(!app.ask_view.is_open(), "nothing heard opens no card");
    // A repeat of the key, ignored.
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(app.voice.is_listening(), "a repeat of the key, ignored");
    // The microphone going away mid-way.
    script.lock().unwrap().error = Some("the microphone is not available".into());
    let _ = app.update(Message::Voice(VoiceMsg::Tick));
    assert_eq!(app.voice.phase, VoicePhase::Idle);
    assert!(!app.voice.mic_on);
    assert!(app.status.contains("not available"), "{}", app.status);
}

/// The voice key: ⇧⌘S, rebindable — and a menu item, "Talk".
#[test]
fn the_voice_key_starts_listening() {
    let (mut app, _script, _) = voice_app("voice-key", "zoom in");
    let _ = app.update(key_press(
        keyboard::Key::Character("s".into()),
        keyboard::Modifiers::COMMAND | keyboard::Modifiers::SHIFT,
    ));
    assert!(app.voice.is_listening());
    assert_eq!(keymap::Action::Voice.menu().title, "Talk");
    assert!(
        app.palette_commands().iter().any(|c| c.title == "Talk"),
        "and in the palette"
    );
}

/// No model yet: the key asks for one, in Settings, rather than listening.
#[test]
fn without_a_model_voice_asks_for_one() {
    let mut app = scanned_app("voice-no-model");
    own_store(&mut app, "voice-no-model");
    app.voice.open_mic = fake_mic;
    MIC.with(|m| *m.borrow_mut() = Some(Arc::new(Mutex::new(MicScript::default()))));
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(!app.voice.is_listening());
    assert!(app.settings.open);
    assert!(app.status.contains("Download"), "{}", app.status);
    // No microphone at all: said, and nothing listens.
    let (mut app, _, _) = voice_app("voice-no-mic", "zoom in");
    MIC.with(|m| *m.borrow_mut() = None);
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(!app.voice.is_listening());
    assert!(app.status.contains("no microphone"), "{}", app.status);
}

fn junk_fetch(
    url: &str,
    max_bytes: u64,
    _cancel: &AtomicBool,
    sink: &mut dyn std::io::Write,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<u64, String> {
    // A speech model's cap is its own size, not a round number; Smart
    // Turn's, fetched beside it where `clew-speak` is here to judge
    // with it, is a few megabytes.
    if url.contains("ggml") {
        assert!(max_bytes > 100_000_000, "the model's own cap: {max_bytes}");
    }
    std::thread::sleep(std::time::Duration::from_millis(200));
    sink.write_all(b"not the model")
        .map_err(|e| e.to_string())?;
    progress(13, Some(13));
    Ok(13)
}

fn failing_fetch(
    url: &str,
    _max_bytes: u64,
    _cancel: &AtomicBool,
    _sink: &mut dyn std::io::Write,
    _progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<u64, String> {
    assert!(url.starts_with("https://huggingface.co/ggerganov/whisper.cpp/"));
    Err("HTTP 403 Forbidden".into())
}

/// Gets a megabyte and a half of a model, then loses the connection — the
/// error naming the signed address a CDN served it from, as Clew's own
/// transport does.
fn dropping_fetch(
    _url: &str,
    _max_bytes: u64,
    _cancel: &AtomicBool,
    sink: &mut dyn std::io::Write,
    _progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<u64, String> {
    sink.write_all(&vec![0u8; 1_500_000])
        .map_err(|e| e.to_string())?;
    Err(
        "https://us.aws.cdn.hf.co/xet-bridge-us/641ab5/32b578?Expires=1793944821\
         &Policy=eyJTdGF0ZW1lbnQiOlt7&Signature=MEUCIFr4ga: the connection closed before \
         all bytes were read (1500000 of 147951465)"
            .into(),
    )
}

/// A download that fails part-way says how far it got and why, in words —
/// not the address it failed at — and what it said goes once Settings,
/// where it is said, is closed.
#[test]
fn a_failed_download_says_why_briefly_until_settings_closes() {
    let mut app = scanned_app("voice-download-dropped");
    own_store(&mut app, "voice-download-dropped");
    let _ = app.update(Message::Settings(SettingsMsg::Open));
    app.voice.fetch = dropping_fetch;
    let task = app.update(Message::Voice(VoiceMsg::Download("base.en")));
    for message in run_task(task) {
        let _ = app.update(message);
    }
    let size = clew_voice::models::find("base.en").unwrap().size_mb;
    let error = app.voice.download_errors.get("base.en").cloned().unwrap();
    assert_eq!(
        error,
        format!("Stopped at 1 of {size} MB: the connection closed")
    );
    assert!(!app.status.contains("https://"), "{}", app.status);
    let _ = app.update(Message::Settings(SettingsMsg::Close));
    assert!(
        app.voice.download_errors.is_empty(),
        "closing Settings keeps it"
    );
}

/// A failed download says why in the reader's language, how far it got
/// in those words too, and the address it failed at cut to its host — a
/// proxy it went through still said.
#[test]
fn a_failed_download_says_why_in_the_readers_language() {
    use crate::app::voice::download_failure;
    use crate::i18n::{Lang, with_lang};
    let model = clew_voice::models::find("base.en").unwrap();
    let signed = "https://us.aws.cdn.hf.co/xet-bridge-us/641ab5/32b578?Expires=1793944821\
                  &Signature=MEUCIFr4ga";
    with_lang(Lang::Fr, || {
        assert_eq!(
            download_failure(
                &format!("{signed}: the transfer took too long and was stopped"),
                704_000_000,
                model
            ),
            format!(
                "Interrompu à 704 sur {} Mo\u{a0}: us.aws.cdn.hf.co\u{a0}: le transfert a \
                 pris trop de temps et a été arrêté",
                model.size_mb
            )
        );
        let said = download_failure(
            &format!("{signed} (through the proxy http://p:3128): connection refused"),
            0,
            model,
        );
        assert!(
            said.starts_with("us.aws.cdn.hf.co (via le proxy http://p:3128)\u{a0}: "),
            "{said}"
        );
    });
    assert_eq!(
        download_failure(&format!("{signed}: HTTP 404 Not Found"), 0, model),
        "us.aws.cdn.hf.co: HTTP 404 Not Found"
    );
    assert_eq!(
        download_failure("the download was closed", 0, model),
        "the download was closed"
    );
}

/// A download that is not the model as published is refused and leaves
/// nothing behind; one that fails says why; Cancel stops one.
#[test]
fn model_downloads_are_verified() {
    let mut app = scanned_app("voice-download");
    own_store(&mut app, "voice-download");
    let model = clew_voice::models::find("base.en").unwrap();
    app.voice.fetch = junk_fetch;
    let task = app.update(Message::Voice(VoiceMsg::Download("base.en")));
    assert!(app.voice.downloads.contains_key("base.en"));
    for message in run_task(task) {
        let _ = app.update(message);
    }
    assert!(app.voice.downloads.is_empty());
    let error = app.voice.download_errors.get("base.en").cloned().unwrap();
    assert!(
        error.contains("does not match the published ggml-base.en.bin"),
        "{error}"
    );
    assert!(!app.voice.installed(model));
    let store = app.voice.store.clone().unwrap();
    // Nothing of the speech model's is left. Smart Turn's folder may
    // be: its download was started beside this one and discarded the
    // same way, leaving the folder it would have landed in.
    let left: Vec<_> = std::fs::read_dir(store.dir())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .filter(|name| name != "turn")
        .collect();
    assert!(left.is_empty(), "left in the store: {left:?}");
    let turn = store.dir().join("turn");
    if turn.is_dir() {
        assert_eq!(std::fs::read_dir(&turn).unwrap().count(), 0);
    }
    app.voice.fetch = failing_fetch;
    let task = app.update(Message::Voice(VoiceMsg::Download("base.en")));
    assert!(app.voice.download_errors.is_empty(), "a new try clears it");
    for message in run_task(task) {
        let _ = app.update(message);
    }
    assert!(app.status.contains("403"), "{}", app.status);
    // Cancelled: whatever it says after is nobody's.
    app.voice.fetch = junk_fetch;
    let task = app.update(Message::Voice(VoiceMsg::Download("base.en")));
    let _ = app.update(Message::Voice(VoiceMsg::CancelDownload("base.en")));
    assert!(app.voice.downloads.is_empty());
    let before = app.status.clone();
    for message in run_task(task) {
        let _ = app.update(message);
    }
    assert_eq!(app.status, before, "a cancelled download says nothing");
    // One of Echo's, whose exact size is published: a download of another
    // size is refused for that before its hash is looked at.
    let task = app.update(Message::Voice(VoiceMsg::Download("small-q5_1")));
    for message in run_task(task) {
        let _ = app.update(message);
    }
    let error = app
        .voice
        .download_errors
        .get("small-q5_1")
        .cloned()
        .unwrap();
    assert!(error.contains("13 bytes, not 190085487"), "{error}");
    // Removing a model that is there.
    std::fs::write(store.path(model), b"x").unwrap();
    assert!(app.voice.installed(model));
    let _ = app.update(Message::Voice(VoiceMsg::RemoveModel("base.en")));
    assert!(!app.voice.installed(model));
}

/// A model downloaded is the one the voice key hears with when the one
/// chosen is not on this computer — and that is kept; one chosen and here
/// stays chosen.
#[test]
fn a_downloaded_model_is_the_one_the_voice_key_uses() {
    // A data directory of its own: config.toml is everyone's.
    let data = test_dir("voice-downloaded-data");
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&data).unwrap();
    let _env = data_dir_override(&data);
    let (mut app, script, _) = voice_app("voice-downloaded", "hello");
    let store = app.voice.store.clone().unwrap();
    let small = app.voice.prefs.model();
    assert_eq!(small.id, "small-q5_1", "the first one chosen");
    std::fs::remove_file(store.path(small)).unwrap();
    // Tiny is downloaded (the transfer itself is left out).
    app.voice.fetch = junk_fetch;
    let _ = app.update(Message::Voice(VoiceMsg::Download("tiny.en")));
    let tiny = clew_voice::models::find("tiny.en").unwrap();
    std::fs::write(store.path(tiny), b"a model").unwrap();
    let _ = app.update(Message::Voice(VoiceMsg::Downloaded {
        id: "tiny.en",
        result: Ok(store.path(tiny)),
    }));
    assert!(app.status.contains("is ready"), "{}", app.status);
    assert_eq!(app.voice.prefs.model, "tiny.en");
    assert_eq!(VoicePrefs::load().model, "tiny.en", "kept");
    // One chosen and here stays chosen when another finishes downloading
    // (picked while it downloaded, say): that one is only said to be here.
    let _ = app.update(Message::Voice(VoiceMsg::Download("base.en")));
    let base = clew_voice::models::find("base.en").unwrap();
    std::fs::write(store.path(base), b"a model").unwrap();
    let _ = app.update(Message::Voice(VoiceMsg::Downloaded {
        id: "base.en",
        result: Ok(store.path(base)),
    }));
    assert_eq!(app.voice.prefs.model, "tiny.en");
    assert!(app.status.contains("is downloaded"), "{}", app.status);
    // And the voice key listens with it, as the status says.
    app.voice.reset_for_test();
    script.lock().unwrap().silence = None;
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(app.voice.is_listening(), "{}", app.status);
    assert!(!app.settings.open);
}

/// The model the voice key hears with, removed while another is on this
/// computer: that one is used, not the removed one asked for again. With
/// none left, the choice stays (Settings offers it to download).
#[test]
fn removing_the_chosen_model_uses_one_still_here() {
    let data = test_dir("voice-removed-data");
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&data).unwrap();
    let _env = data_dir_override(&data);
    let (mut app, script, _) = voice_app("voice-removed", "hello");
    let store = app.voice.store.clone().unwrap();
    let small = app.voice.prefs.model();
    assert!(app.voice.installed(small));
    let tiny = clew_voice::models::find("tiny.en").unwrap();
    std::fs::write(store.path(tiny), b"a model").unwrap();
    let _ = app.update(Message::Voice(VoiceMsg::RemoveModel("small-q5_1")));
    assert!(!app.voice.installed(small));
    assert_eq!(app.voice.prefs.model, "tiny.en");
    assert_eq!(VoicePrefs::load().model, "tiny.en", "kept");
    app.voice.reset_for_test();
    script.lock().unwrap().silence = None;
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(app.voice.is_listening(), "{}", app.status);
    // Removing one not chosen leaves the choice alone.
    std::fs::write(store.path(small), b"a model").unwrap();
    let _ = app.update(Message::Voice(VoiceMsg::RemoveModel("small-q5_1")));
    assert_eq!(app.voice.prefs.model, "tiny.en");
    // The last one gone: still chosen, to download again.
    let _ = app.update(Message::Voice(VoiceMsg::RemoveModel("tiny.en")));
    assert_eq!(app.voice.prefs.model, "tiny.en");
}

/// The voice settings are kept in config.toml, and read back.
#[test]
fn voice_settings_are_kept() {
    // A data directory of its own: config.toml is everyone's.
    let data = test_dir("voice-prefs-data");
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&data).unwrap();
    let _env = data_dir_override(&data);
    let mut app = scanned_app("voice-prefs");
    assert_eq!(app.voice.prefs, VoicePrefs::default(), "none kept yet");
    let _ = app.update(Message::Voice(VoiceMsg::PickModel("large-v3-turbo-q5_0")));
    let _ = app.update(Message::Voice(VoiceMsg::SetLanguage(Some("de"))));
    let read = VoicePrefs::load();
    assert_eq!(read, app.voice.prefs);
    assert_eq!(read.model, "large-v3-turbo-q5_0");
    assert_eq!(read.language.as_deref(), Some("de"));
    // An unknown model is not taken.
    let _ = app.update(Message::Voice(VoiceMsg::PickModel("huge")));
    assert_eq!(app.voice.prefs.model, "large-v3-turbo-q5_0");
    let _ = app.update(Message::Voice(VoiceMsg::SetLanguage(None)));
    assert_eq!(VoicePrefs::load().language, None);
}

/// A command said in the reader's language, as the palette shows it: with
/// or without its category, the words that only say "do it" left out —
/// and nothing more, nothing that puts away what it would show.
#[test]
fn a_command_is_heard_in_the_language_the_palette_shows() {
    use crate::app::voice::said_as_shown;
    use crate::i18n::Lang;
    let zh = [
        "调用图",
        "视图：隐藏缩略图",
        "视图：显示缩略图",
        "打开文件夹…",
    ];
    assert_eq!(said_as_shown(Lang::Zh, "打开调用图", &zh), Some(0));
    assert_eq!(said_as_shown(Lang::Zh, "请打开调用图。", &zh), Some(0));
    assert_eq!(said_as_shown(Lang::Zh, "显示缩略图", &zh), Some(2));
    assert_eq!(said_as_shown(Lang::Zh, "隐藏缩略图", &zh), Some(1));
    assert_eq!(said_as_shown(Lang::Zh, "视图：隐藏缩略图", &zh), Some(1));
    assert_eq!(said_as_shown(Lang::Zh, "打开文件夹", &zh), Some(3));
    assert_eq!(
        said_as_shown(Lang::Zh, "关闭缩略图", &zh),
        None,
        "close never shows it"
    );
    assert_eq!(
        said_as_shown(Lang::Zh, "解释一下调用图", &zh),
        None,
        "a request, for Ask"
    );
    let fr = [
        "Graphe d’appels",
        "Affichage : Masquer la minimap",
        "Atteindre la ligne…",
    ];
    assert_eq!(
        said_as_shown(Lang::Fr, "Ouvre le graphe d'appels.", &fr),
        Some(0)
    );
    assert_eq!(said_as_shown(Lang::Fr, "Masquer la minimap", &fr), Some(1));
    // Clew's own as shown, beside a plugin's shown alike but for its id in
    // brackets: the title said whole is Clew's; with the id, the plugin's.
    let alike = ["Graphe d’appels (acme)", "Graphe d’appels"];
    assert_eq!(
        said_as_shown(Lang::Fr, "Ouvre le graphe d'appels", &alike),
        Some(1)
    );
    assert_eq!(
        said_as_shown(Lang::Fr, "Graphe d'appels acme", &alike),
        Some(0)
    );
    // Said formally, or to a group: the longer word is the one left out
    // ("ouvrez", not "ouvre" and a "z").
    assert_eq!(
        said_as_shown(Lang::Fr, "Ouvrez le graphe d'appels", &fr),
        Some(0)
    );
    assert_eq!(
        said_as_shown(
            Lang::Fr,
            "Affichez le graphe d'appels, s'il vous plaît",
            &fr
        ),
        Some(0)
    );
    assert_eq!(
        said_as_shown(Lang::Fr, "Allez aux paramètres", &["Paramètres"]),
        Some(0)
    );
    assert_eq!(
        said_as_shown(
            Lang::Fr,
            "Ouvrez une nouvelle fenêtre",
            &["Nouvelle fenêtre"]
        ),
        Some(0)
    );
    assert_eq!(said_as_shown(Lang::Fr, "Atteindre la ligne", &fr), Some(2));
    assert_eq!(
        said_as_shown(Lang::Fr, "Pourquoi le graphe d'appels ?", &fr),
        None
    );
    assert_eq!(
        said_as_shown(Lang::Ko, "호출 그래프 열어 줘", &["호출 그래프"]),
        Some(0)
    );
    assert_eq!(
        said_as_shown(Lang::Ko, "호출 그래프를 보여주세요", &["호출 그래프"]),
        Some(0)
    );
    assert_eq!(
        said_as_shown(Lang::Ja, "コールグラフを開いてください", &["コールグラフ"]),
        Some(0)
    );
    assert_eq!(
        said_as_shown(Lang::Ja, "コールグラフ", &["コールグラフ", "コールグラフ"]),
        None,
        "two fit: neither runs"
    );
    assert_eq!(
        said_as_shown(Lang::En, "Call Graph", &["Call Graph"]),
        None,
        "English is the word matcher's"
    );
}

/// The voice panel's command examples, in each language, run the commands
/// they name: each catalog names a command as its palette shows it.
#[test]
fn each_languages_examples_run_what_they_say() {
    use crate::i18n::{Lang, lookup, with_lang};
    use crate::ui::TRY_SAYING;
    for lang in Lang::ALL {
        with_lang(lang, || {
            let words = |example: &str| {
                lookup(example)
                    .trim_matches(['“', '”', '「', '」', '«', '»', ' ', '\u{a0}'])
                    .to_string()
            };
            let (mut app, script, _) = voice_app(
                &format!("voice-example-{}", lang.code()),
                &words(TRY_SAYING[0].0),
            );
            say(&mut app, &script);
            assert_eq!(
                app.voice.heard.as_ref().map(|h| &h.outcome),
                Some(&HeardOutcome::Ran("Call Graph".into())),
                "{}: {:?}",
                lang.code(),
                words(TRY_SAYING[0].0)
            );
            let (mut app, script, _) = voice_app(
                &format!("voice-example-debug-{}", lang.code()),
                &words(TRY_SAYING[4].0),
            );
            say(&mut app, &script);
            assert_eq!(
                app.voice.heard.as_ref().map(|h| &h.outcome),
                Some(&HeardOutcome::Confirm("Debug".into())),
                "{}: {:?}",
                lang.code(),
                words(TRY_SAYING[4].0)
            );
            // Hiding the minimap: what the palette offers while it shows.
            app.show_minimap = true;
            let commands = app.palette_commands();
            let shown: Vec<&str> = commands.iter().map(|c| c.shown()).collect();
            let titles: Vec<&str> = commands.iter().map(|c| c.title.as_str()).collect();
            let said = words(TRY_SAYING[1].0);
            let found = clew_voice::intent::command(&said, &titles)
                .or_else(|| crate::app::voice::said_as_shown(lang, &said, &shown));
            assert_eq!(
                found.map(|i| titles[i]),
                Some("View: Hide Minimap"),
                "{}: {said:?}",
                lang.code()
            );
        });
    }
}

/// The recognizer hears `words` from now on.
fn hears(app: &mut App, words: &str) {
    app.voice.transcriber = Arc::new(Hears {
        words: words.into(),
        hints: Mutex::new(Vec::new()),
        heard_audio: Mutex::new(0),
        model: Mutex::new(None),
    });
}

/// Say `words`, and land the file a pane then waits for, as the runtime
/// would.
fn say_words(app: &mut App, script: &Arc<Mutex<MicScript>>, words: &str) {
    hears(app, words);
    say(app, script);
    let pane = app.proj.active;
    if let Some(req) = app.proj.link.pane_pending[pane] {
        let open = app.proj.link.pane_opening[pane]
            .clone()
            .filter(|o| o.req == req)
            .expect("the pane's open is kept");
        land_active_load(app, open.abs, open.target);
    }
}

/// The Outline is opened by its name, or by what it is of a document; what is
/// listed there is gone to by its own.
#[test]
fn the_outline_is_opened_and_gone_through_by_saying_so() {
    for (i, words) in [
        "Open the outline.",
        "Show the outline",
        "Show me the table of contents.",
    ]
    .into_iter()
    .enumerate()
    {
        let (mut app, script, _) = voice_app(&format!("told-outline-{i}"), "");
        app.show_left_sidebar = false;
        open_synchronously(&mut app, "src/lib.rs", None);
        dismiss_overlays(&mut app);
        say_words(&mut app, &script, words);
        assert_eq!(app.sidebar, SidebarTab::Outline, "{words}: {}", app.status);
        assert!(app.outline_shows(), "{words}");
        let outline = app.outline().expect("the file's");
        let last = outline.parts.last().expect("a part");
        say_words(&mut app, &script, &format!("open {}", last.name));
        assert_eq!(caret_line(&app), Some(last.line), "{}", app.status);
    }
}

/// The caret's line in the active pane, 1-based.
fn caret_line(app: &App) -> Option<usize> {
    app.active_viewer()?.caret.map(|(line, _)| line + 1)
}

/// What was done with what was heard.
fn ran(app: &App) -> Option<&str> {
    match &app.voice.heard.as_ref()?.outcome {
        HeardOutcome::Ran(done) => Some(done),
        _ => None,
    }
}

/// "Center the view on parse config", said, is done — it went to Ask, a
/// question no one asked: the function is brought to the middle of the
/// view, all of it, where a jump puts its head near the top; one too long
/// to fit is put as a jump puts it; a line is brought to the middle
/// itself. And a name said nearly — a word of it, or a letter off, as a
/// recognizer spells what it has never read — is the symbol nearest it,
/// where one is: between several as near, it is left to Ask.
#[test]
fn the_view_is_centred_on_what_is_named() {
    let (mut app, script, _) = voice_app("voice-centre", "");
    let root = app.proj.project.as_ref().unwrap().root.clone();
    // Forty short functions, one of them `parse_config`, and one too long
    // for the view.
    let mut source = String::new();
    for i in 0..40 {
        let name = if i == 20 {
            "parse_config".to_string()
        } else {
            format!("step_{i}")
        };
        source.push_str(&format!(
            "pub fn {name}() -> u32 {{\n    let a = {i};\n    let b = a + 1;\n    a + b\n}}\n\n"
        ));
    }
    source.push_str("pub fn long_walk() -> u32 {\n    let mut total = 0;\n");
    for i in 0..60 {
        source.push_str(&format!("    total += {i};\n"));
    }
    source.push_str("    total\n}\n");
    std::fs::write(root.join("src/lib.rs"), &source).unwrap();
    let files = app.proj.project.as_ref().unwrap().files.clone();
    let indexed = app.update(Message::Watch(WatchMsg::SymbolIndexDone {
        stamp: Stamp {
            root: Some(root.clone()),
            epoch: app.project_epoch,
            conn: None,
        },
        indexed: index::build_indexed(&root, files),
    }));
    settle_imports(&mut app, indexed);
    open_synchronously(&mut app, "src/lib.rs", None);
    let line_height = app.line_height();
    let view = 30.0 * line_height;
    {
        let v = app.active_viewer_mut().unwrap();
        v.viewport_h = view;
        v.bounds_h = view;
        v.viewport_measured = true;
    }
    // Where `parse_config` is: its first line, 1-based, and its five lines'
    // middle.
    let first = 20 * 6 + 1;
    let middle = (first as f32 - 1.0 + 2.5) * line_height;
    let seen_middle = |app: &App| app.active_viewer().unwrap().scroll_y + view / 2.0;
    // A jump: its head near the top of the view.
    say_words(&mut app, &script, "Go to parse config.");
    assert_eq!(ran(&app), Some("parse_config"), "{}", app.status);
    assert_eq!(caret_line(&app), Some(first));
    let jumped = app.active_viewer().unwrap().scroll_y;
    assert!(
        (first as f32 - 1.0) * line_height - jumped < 5.0 * line_height,
        "{jumped}"
    );
    // Centred: all of it in the middle — in the ways it is said.
    for said in [
        "Center the view on parse config.",
        "Center the view at the parse_config function",
        "center on parse config",
        "Centre on parse config.",
        "Focus on parse config",
        "bring parse config into view",
        "Can you center the view on parse config, please?",
    ] {
        // From somewhere else each time.
        say_words(&mut app, &script, "Go to line 1.");
        say_words(&mut app, &script, said);
        assert_eq!(ran(&app), Some("parse_config"), "{said}: {}", app.status);
        assert_eq!(caret_line(&app), Some(first), "{said}");
        assert!(
            (seen_middle(&app) - middle).abs() <= line_height,
            "{said}: {} for {middle}",
            seen_middle(&app)
        );
    }
    assert!(
        app.active_viewer().unwrap().scroll_y < jumped,
        "no higher than a jump puts it"
    );
    // The next jump is a jump again.
    say_words(&mut app, &script, "Go to line 1.");
    say_words(&mut app, &script, "Go to parse config.");
    assert_eq!(app.active_viewer().unwrap().scroll_y, jumped);
    // Too long for the view: as a jump puts it, its head near the top.
    say_words(&mut app, &script, "Center the view on long walk.");
    assert_eq!(ran(&app), Some("long_walk"), "{}", app.status);
    let long = 40 * 6 + 1;
    let top = app.active_viewer().unwrap().scroll_y;
    assert!(
        (long as f32 - 1.0) * line_height - top < 5.0 * line_height,
        "{top}"
    );
    // A line: in the middle itself.
    say_words(&mut app, &script, "Center the view on line 100.");
    assert_eq!(caret_line(&app), Some(100), "{}", app.status);
    assert!(
        (seen_middle(&app) - 99.5 * line_height).abs() <= line_height,
        "{}",
        seen_middle(&app)
    );
    // Said nearly: a word of its name, and a letter off it.
    for said in ["Center on the config function", "focus on pars config"] {
        say_words(&mut app, &script, "Go to line 1.");
        say_words(&mut app, &script, said);
        assert_eq!(ran(&app), Some("parse_config"), "{said}: {}", app.status);
    }
    // "Step" is a word of thirty-nine names: not one of them picked.
    assert!(app.spoken("center on step").is_none());
    // And nothing like it named: Ask's.
    assert!(app.spoken("center on the checkout flow").is_none());
}

/// A line said is gone to — in figures or in words — and a line said with no
/// file open goes to Ask, which can say there is none.
#[test]
fn a_line_said_is_gone_to() {
    let (mut app, script, _) = voice_app("voice-line", "");
    say_words(&mut app, &script, "Go to line 4.");
    assert!(
        app.voice
            .heard
            .as_ref()
            .is_some_and(|h| h.outcome == HeardOutcome::Asked),
        "no file is open"
    );
    open_synchronously(&mut app, "src/lib.rs", None);
    say_words(&mut app, &script, "Go to line 4.");
    assert_eq!(caret_line(&app), Some(4), "{}", app.status);
    assert_eq!(ran(&app), Some("Line 4"));
    say_words(&mut app, &script, "line two");
    assert_eq!(caret_line(&app), Some(2));
    // Past the end: the last line.
    say_words(&mut app, &script, "go to line 900");
    assert_eq!(
        caret_line(&app),
        Some(app.active_viewer().unwrap().lines.len())
    );
    // The palette's own "Go to Line…" asks for one; said without a number,
    // that is what runs.
    say_words(&mut app, &script, "Go to Line");
    assert_eq!(ran(&app), Some("Go to Line…"));
}

/// A long file is moved through by voice as by its keys: by a screen, by
/// lines, to either end; and folded and unfolded.
#[test]
fn a_file_is_scrolled_and_folded_by_voice() {
    let (mut app, script, _) = voice_app("voice-scroll", "");
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let body: String = (0..120)
        .map(|i| format!("fn f{i}() {{\n    let x = {i};\n}}\n"))
        .collect();
    std::fs::write(root.join("src/long.rs"), body).unwrap();
    scan_synchronously(&mut app, root);
    open_synchronously(&mut app, "src/long.rs", None);
    let line_height = app.line_height();
    app.active_viewer_mut().unwrap().viewport_h = 20.0 * line_height;
    let scroll = |app: &App| app.active_viewer().unwrap().scroll_y;

    say_words(&mut app, &script, "Scroll down.");
    assert_eq!(ran(&app), Some("Scroll Down"), "{}", app.status);
    assert_eq!(scroll(&app), 19.0 * line_height, "a screen, less a line");
    assert_eq!(caret_line(&app), Some(20), "the caret goes as far");
    say_words(&mut app, &script, "scroll down 10 lines");
    assert_eq!(scroll(&app), 29.0 * line_height);
    say_words(&mut app, &script, "Scroll up five lines.");
    assert_eq!(scroll(&app), 24.0 * line_height);
    say_words(&mut app, &script, "scroll up");
    assert_eq!(scroll(&app), 5.0 * line_height);

    // Near the end, down is still down: on until the last line is the
    // first in view, as the wheel goes.
    let rows = app.active_viewer().unwrap().content_rows() as f32;
    app.active_viewer_mut().unwrap().scroll_y = (rows - 10.0) * line_height;
    say_words(&mut app, &script, "scroll down");
    assert_eq!(scroll(&app), (rows - 1.0) * line_height);
    say_words(&mut app, &script, "Go to the end of the file.");
    assert_eq!(ran(&app), Some("Go to End of File"));
    assert_eq!(
        caret_line(&app),
        Some(app.active_viewer().unwrap().lines.len())
    );
    say_words(&mut app, &script, "go to top of file");
    assert_eq!(caret_line(&app), Some(1));

    say_words(&mut app, &script, "Fold all.");
    assert_eq!(ran(&app), Some("Fold All"));
    assert!(!app.active_viewer().unwrap().collapsed.is_empty());
    say_words(&mut app, &script, "unfold all");
    assert!(app.active_viewer().unwrap().collapsed.is_empty());
}

/// The debugger by voice: a breakpoint on a line said, the program stepped
/// with no yes for each step, a watch added and taken away; starting and
/// stopping it still asks — and the yes, or the no, can be said.
#[test]
fn the_debugger_is_driven_by_voice() {
    let (mut app, script, _) = voice_app("voice-debug", "");
    open_synchronously(&mut app, "src/lib.rs", None);
    let abs = app.active_viewer().unwrap().abs.clone();
    say_words(&mut app, &script, "Breakpoint on line 4.");
    assert_eq!(ran(&app), Some("Breakpoint on line 4"), "{}", app.status);
    assert!(
        app.debug
            .breakpoints
            .get(&abs)
            .is_some_and(|b| b.contains_key(&4))
    );
    // No line 90: nothing set, and said so.
    say_words(&mut app, &script, "Breakpoint on line 90.");
    assert!(
        !app.debug
            .breakpoints
            .get(&abs)
            .is_some_and(|b| b.contains_key(&90))
    );
    assert!(app.status.contains("no line 90"), "{}", app.status);
    assert!(
        matches!(
            app.voice.heard.as_ref().map(|h| &h.outcome),
            Some(HeardOutcome::Failed(_))
        ),
        "not shown as done"
    );
    say_words(&mut app, &script, "toggle breakpoint on line four");
    assert!(
        !app.debug
            .breakpoints
            .get(&abs)
            .is_some_and(|b| b.contains_key(&4))
    );

    // Starting asks; "no" says no, "yes" runs it. How to answer is said
    // first, before what was heard: a long utterance cut off at the end of
    // the status bar takes nothing of it.
    say_words(&mut app, &script, "Start debugging.");
    assert_eq!(app.voice.confirm.as_ref().map(|w| w.said()), Some("Debug"));
    assert_eq!(
        app.status,
        "Debug? Say yes or no (heard “Start debugging.”)"
    );
    say_words(&mut app, &script, "No, never mind.");
    assert!(app.voice.confirm.is_none());
    assert!(app.status.contains("Debug"), "{}", app.status);
    say_words(&mut app, &script, "Start debugging.");
    say_words(&mut app, &script, "Yes, run it.");
    assert!(app.voice.confirm.is_none());
    assert_eq!(ran(&app), Some("Debug"));
    // Something else said instead puts the question away and is read as
    // itself.
    say_words(&mut app, &script, "Start debugging.");
    say_words(&mut app, &script, "go to line 2");
    assert!(app.voice.confirm.is_none());
    assert_eq!(caret_line(&app), Some(2));

    // A program stopped: each step runs as said.
    app.debug.session = Some(DebugSession {
        client: None,
        status: DebugStatus::Stopped,
        exit_code: None,
        thread_id: Some(1),
        frames: Vec::new(),
        scopes: Vec::new(),
        watches: Vec::new(),
        output: Vec::new(),
        current: None,
        program: PathBuf::from("/bin/true"),
        args: Vec::new(),
        cwd: PathBuf::from("/"),
        addr: None,
        takes_input: false,
    });
    for (said, title) in [
        ("Step over.", "Debug: Step Over"),
        ("step into", "Debug: Step Into"),
        ("Step Out", "Debug: Step Out"),
        ("continue", "Debug: Continue"),
    ] {
        say_words(&mut app, &script, said);
        assert_eq!(ran(&app), Some(title), "{said}: {}", app.status);
        assert!(app.voice.confirm.is_none(), "{said}");
    }
    say_words(&mut app, &script, "Stop debugging.");
    assert_eq!(
        app.voice.confirm.as_ref().map(|w| w.said()),
        Some("Debug: Stop")
    );
    say_words(&mut app, &script, "cancel");
    assert!(app.voice.confirm.is_none());

    say_words(&mut app, &script, "Watch cart total.");
    assert_eq!(app.debug.watches, ["cart total"]);
    say_words(&mut app, &script, "stop watching cart total");
    assert!(app.debug.watches.is_empty());
    say_words(&mut app, &script, "Turn on hover evaluation.");
    assert_eq!(
        app.voice.confirm.as_ref().map(|w| w.said()),
        Some("Debug: Turn On Hover Evaluation"),
        "evaluating in the program as the mouse moves asks"
    );
}

/// Words to look for, a file and a symbol said by name, Settings' pages and
/// the find bar's matches: each where it is said to be.
#[test]
fn what_is_named_is_found_and_opened() {
    let (mut app, script, _) = voice_app("voice-named", "");
    // The project's symbols, indexed as the runtime does in a task.
    let files = app.proj.project.as_ref().unwrap().files.clone();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let indexed = app.update(Message::Watch(WatchMsg::SymbolIndexDone {
        stamp: Stamp {
            root: Some(root.clone()),
            epoch: app.project_epoch,
            conn: None,
        },
        indexed: index::build_indexed(&root, files),
    }));
    settle_imports(&mut app, indexed);
    say_words(&mut app, &script, "Open notes dot txt.");
    assert_eq!(
        app.active_viewer().map(|v| v.rel.as_str()),
        Some("notes.txt"),
        "{}",
        app.status
    );
    // An extension misheard: the file of that name.
    say_words(&mut app, &script, "Open, lib.ide,");
    assert_eq!(
        app.active_viewer().map(|v| v.rel.as_str()),
        Some("src/lib.rs"),
        "{}",
        app.status
    );
    // Its name run into the word before it, as whisper writes it now and
    // then: opened all the same — and a word that only starts with "open"
    // is left to Ask.
    say_words(&mut app, &script, "Opennotes.txt");
    assert_eq!(
        app.active_viewer().map(|v| v.rel.as_str()),
        Some("notes.txt"),
        "{}",
        app.status
    );
    assert!(app.spoken("opener").is_none());
    say_words(&mut app, &script, "Go to origin.");
    assert_eq!(ran(&app), Some("origin"), "{}", app.status);
    let v = app.active_viewer().unwrap();
    assert_eq!(v.rel, "src/lib.rs");
    assert_eq!(caret_line(&app), Some(3));

    say_words(&mut app, &script, "Find point.");
    assert!(app.proj.find.open);
    assert_eq!(app.proj.find.query, "point");
    assert_eq!(app.proj.find.matches.len(), 3);
    say_words(&mut app, &script, "find next");
    assert_eq!(app.proj.find.current, 1, "{}", app.status);
    say_words(&mut app, &script, "find previous");
    assert_eq!(app.proj.find.current, 0);
    say_words(&mut app, &script, "close find");
    assert!(!app.proj.find.open);

    // What is not a file's name, nor words to find, is a question.
    for question in [
        "Open it.",
        "Show me.",
        "Find where the origin is worked out.",
    ] {
        say_words(&mut app, &script, question);
        assert!(
            app.voice
                .heard
                .as_ref()
                .is_some_and(|h| h.outcome == HeardOutcome::Asked),
            "{question}: {}",
            app.status
        );
        app.proj.ask_input.clear();
    }

    say_words(&mut app, &script, "Search for needle.");
    assert_eq!(app.proj.search.query, "needle");
    assert_eq!(app.sidebar, SidebarTab::Search);

    say_words(&mut app, &script, "Open the voice settings.");
    assert!(app.settings.open, "{}", app.status);
    assert_eq!(app.settings.page, SettingsPage::Voice);
}

/// The phrases are heard in the reader's language too; whisper is told the
/// titles, not them.
#[test]
fn phrases_are_heard_in_the_readers_language() {
    use crate::i18n::{Lang, with_lang};
    with_lang(Lang::Fr, || {
        let (mut app, script, hears) = voice_app("voice-phrase-fr", "");
        open_synchronously(&mut app, "src/lib.rs", None);
        say_words(&mut app, &script, "Aller à la ligne 4.");
        assert_eq!(caret_line(&app), Some(4), "{}", app.status);
        drop(hears);
        // A title beginning as a phrase does is the title: "Rechercher les
        // références" is Find References, not a search for "les références".
        app.active_viewer_mut().unwrap().caret = Some((2, 7));
        say_words(&mut app, &script, "Rechercher les références");
        assert_eq!(ran(&app), Some("Find References"), "{}", app.status);
        assert!(app.proj.search.query.is_empty());
        say_words(&mut app, &script, "Débogage");
        assert!(
            matches!(
                &app.voice.confirm,
                Some(crate::app::voice::Waiting::Command(t)) if t == "Debug"
            ),
            "{:?}",
            app.voice.confirm
        );
        say_words(&mut app, &script, "Oui, vas-y.");
        assert_eq!(ran(&app), Some("Debug"), "{}", app.status);
    });
    with_lang(Lang::Zh, || {
        let (mut app, script, _) = voice_app("voice-phrase-zh", "");
        open_synchronously(&mut app, "src/lib.rs", None);
        say_words(&mut app, &script, "跳到第3行。");
        assert_eq!(caret_line(&app), Some(3), "{}", app.status);
        say_words(&mut app, &script, "在第2行设置断点");
        let abs = app.active_viewer().unwrap().abs.clone();
        assert!(
            app.debug
                .breakpoints
                .get(&abs)
                .is_some_and(|b| b.contains_key(&2)),
            "{}",
            app.status
        );
    });
    let (mut app, script, hears) = voice_app("voice-phrase-hint", "go to line 2");
    open_synchronously(&mut app, "src/lib.rs", None);
    say(&mut app, &script);
    let hints = hears.hints.lock().unwrap();
    // The titles, and nothing that whisper might hear in what was not
    // clearly said.
    assert!(hints[0].contains("scroll down"), "{}", hints[0]);
    assert!(!hints[0].contains("breakpoint on line"), "{}", hints[0]);
    assert!(
        !hints[0].split(", ").any(|w| w == "talk"),
        "the voice key's own command: {}",
        hints[0]
    );
}

/// Every command the window offers runs when its name is said, in each
/// language — with a file open, its find bar up and a program stopped in
/// the debugger, so that every command is offered.
#[test]
fn every_command_runs_when_its_name_is_said() {
    use crate::i18n::{Lang, with_lang};
    let (mut app, _script, _) = voice_app("voice-every-command", "");
    open_synchronously(&mut app, "src/lib.rs", None);
    app.active_viewer_mut().unwrap().caret = Some((2, 7));
    let _ = app.update(Message::Editor(EditorMsg::FindOpened));
    app.debug.session = Some(DebugSession {
        client: None,
        status: DebugStatus::Stopped,
        exit_code: None,
        thread_id: Some(1),
        frames: Vec::new(),
        scopes: Vec::new(),
        watches: Vec::new(),
        output: Vec::new(),
        current: None,
        program: PathBuf::from("/bin/true"),
        args: Vec::new(),
        cwd: PathBuf::from("/"),
        addr: None,
        takes_input: false,
    });
    for lang in Lang::ALL {
        with_lang(lang, || {
            let commands = app.palette_commands();
            let titles: Vec<&str> = commands.iter().map(|c| c.title.as_str()).collect();
            let shown: Vec<&str> = commands.iter().map(|c| c.shown()).collect();
            let mut unheard = Vec::new();
            for (i, command) in commands.iter().enumerate() {
                let said = command.shown().trim_end_matches('…');
                let found = clew_voice::intent::command(said, &titles)
                    .or_else(|| crate::app::voice::said_as_shown(lang, said, &shown));
                if found.map(|f| titles[f]) != Some(titles[i]) {
                    unheard.push(format!("{said:?} → {:?}", found.map(|f| titles[f])));
                }
            }
            assert!(unheard.is_empty(), "{}: {unheard:#?}", lang.code());
        });
    }
    // And as the README says them.
    let commands = app.palette_commands();
    let titles: Vec<&str> = commands.iter().map(|c| c.title.as_str()).collect();
    for (said, title) in [
        ("scroll down", "Scroll Down"),
        ("go to the end of the file", "Go to End of File"),
        ("fold all", "Fold All"),
        ("unfold all", "Unfold All"),
        ("fold here", "Toggle Fold Here"),
        ("find next", "Find Next"),
        ("find previous", "Find Previous"),
        ("close find", "Find: Close"),
        ("step over", "Debug: Step Over"),
        ("continue", "Debug: Continue"),
        ("voice settings", "Settings: Voice"),
        ("full screen", "Window: Full Screen"),
        ("maximize", "Window: Toggle Maximize"),
        ("maximize the window", "Window: Toggle Maximize"),
        // The sidebar's tabs, by their names: the reader's notes, said as
        // theirs or not.
        ("my notes", "Sidebar: Notes"),
        ("show my notes", "Sidebar: Notes"),
        ("show my progress", "Sidebar: Progress"),
        // The caret's own command, of the same name, unless the sidebar is
        // said.
        ("call hierarchy", "Call Hierarchy"),
        ("sidebar call hierarchy", "Sidebar: Call Hierarchy"),
        ("margin explanations", "Margin: Explanations"),
        ("margin calls", "Margin: Calls"),
        ("margin history", "Margin: History"),
        // The four ways to run it, by their plain names: "run" is a word
        // that elsewhere only says "do it".
        ("run", "Run"),
        ("debug", "Debug"),
        ("fake run", "Fake Run"),
        ("fake debug", "Fake Debug"),
        ("run test", "Run Test"),
    ] {
        assert_eq!(
            clew_voice::intent::command(said, &titles).map(|i| titles[i]),
            Some(title),
            "{said:?}"
        );
    }
    // And by the names two of them had, as the window hears a command.
    for (said, title) in [
        ("run without debugging", "Run"),
        ("start debugging", "Debug"),
    ] {
        assert_eq!(
            crate::app::palette::command_said(said, &commands).map(|i| titles[i]),
            Some(title),
            "{said:?}"
        );
    }
}

/// What is said is heard with the model listening began with: one another
/// window picks meanwhile — not downloaded, say — is the next listen's.
#[test]
fn listening_keeps_the_model_it_began_with() {
    let (mut app, script, hears) = voice_app("voice-model-kept", "hello");
    let began = app.voice.prefs.model();
    let store = app.voice.store.clone().unwrap();
    app.voice.reset_for_test();
    script.lock().unwrap().silence = None;
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(app.voice.is_listening(), "{}", app.status);
    // Another window's pick, handed to this one by the shell.
    app.voice.prefs.model = "tiny.en".into();
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    for message in run_task(task) {
        let _ = app.update(message);
    }
    assert_eq!(
        hears.model.lock().unwrap().as_deref(),
        Some(store.path(began).as_path())
    );
}

/// A model picked while listening, and there to hear with, is the next
/// listen's: the microphone is opened again for it.
#[test]
fn a_model_picked_while_listening_is_the_next_listens() {
    let (mut app, script, hears) = voice_app("voice-model-next", "hello");
    let began = app.voice.prefs.model();
    let store = app.voice.store.clone().unwrap();
    let tiny = clew_voice::models::find("tiny.en").unwrap();
    std::fs::write(store.path(tiny), b"a model").unwrap();
    app.voice.reset_for_test();
    script.lock().unwrap().silence = None;
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    let _ = app.update(Message::Voice(VoiceMsg::PickModel("tiny.en")));
    let mut say = || {
        script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
        let task = app.update(Message::Voice(VoiceMsg::Tick));
        for message in run_task(task) {
            let _ = app.update(message);
        }
        assert!(app.voice.is_listening());
        hears.model.lock().unwrap().clone()
    };
    assert_eq!(say(), Some(store.path(began)), "as listening began");
    assert_eq!(say(), Some(store.path(tiny)));
    assert!(script.lock().unwrap().stopped, "opened again for it");
}

/// A model downloading is not downloaded again in another window — both
/// wrote one partial file, and the first to finish moved the other's
/// half-written bytes into place — and, chosen, it stays chosen when
/// another one finishes first.
#[test]
fn a_model_on_its_way_is_neither_downloaded_twice_nor_passed_over() {
    let data = test_dir("voice-coming-data");
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&data).unwrap();
    let _env = data_dir_override(&data);
    let (mut app, _script, _) = voice_app("voice-coming", "hello");
    let store = app.voice.store.clone().unwrap();
    let small = app.voice.prefs.model();
    std::fs::remove_file(store.path(small)).unwrap();
    app.voice.fetch = junk_fetch;
    // The chosen model, on its way in this window (its transfer not run).
    let small_transfer = app.update(Message::Voice(VoiceMsg::Download(small.id)));
    assert!(app.voice.downloads.contains_key(small.id));
    let mut other = blank_app();
    other.voice.store = Some(store.clone());
    other.voice.fetch = junk_fetch;
    let _ = other.update(Message::Voice(VoiceMsg::Download(small.id)));
    assert!(other.voice.downloads.is_empty(), "downloaded twice");
    assert!(
        other.status.contains("already downloading"),
        "{}",
        other.status
    );
    // Tiny, finished first, does not take its place.
    let _tiny_transfer = app.update(Message::Voice(VoiceMsg::Download("tiny.en")));
    let tiny = clew_voice::models::find("tiny.en").unwrap();
    std::fs::write(store.path(tiny), b"a model").unwrap();
    let _ = app.update(Message::Voice(VoiceMsg::Downloaded {
        id: "tiny.en",
        result: Ok(store.path(tiny)),
    }));
    assert_eq!(app.voice.prefs.model, small.id);
    assert!(app.status.contains("is downloaded"), "{}", app.status);
    // Its transfer over, another window may download it.
    drop(small_transfer);
    let _ = app.update(Message::Voice(VoiceMsg::CancelDownload(small.id)));
    let _ = other.update(Message::Voice(VoiceMsg::Download(small.id)));
    assert!(
        other.voice.downloads.contains_key(small.id),
        "{}",
        other.status
    );
}

// ---- Smart Turn: when the speaker has finished ---------------------------

/// A judge that answers what the test says it will, in order, and keeps
/// how much audio each judgement was given.
#[derive(Default)]
struct FakeJudge {
    answers: Mutex<Vec<Result<f32, String>>>,
    asked: Mutex<Vec<usize>>,
    warmed: Mutex<usize>,
}

impl crate::app::turn::Judging for FakeJudge {
    fn warm(&self, _file: &std::path::Path) -> Result<(), String> {
        *self.warmed.lock().unwrap() += 1;
        Ok(())
    }
    fn judge(&self, _file: &std::path::Path, samples: &[f32]) -> Result<f32, String> {
        self.asked.lock().unwrap().push(samples.len());
        let mut answers = self.answers.lock().unwrap();
        if answers.is_empty() {
            Err("not answered".into())
        } else {
            answers.remove(0)
        }
    }
}

/// [`voice_app`] with Smart Turn: its model "downloaded" (a file of its
/// size), judged by a judge that answers `answers`; and listening begun.
fn turn_app(
    tag: &str,
    answers: Vec<Result<f32, String>>,
    model: bool,
) -> (App, Arc<Mutex<MicScript>>, Arc<FakeJudge>) {
    let (mut app, script, judge) = judged_app(tag, answers, model);
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(app.voice.is_listening(), "{}", app.status);
    (app, script, judge)
}

/// [`turn_app`]'s app, the microphone not yet turned on.
fn judged_app(
    tag: &str,
    answers: Vec<Result<f32, String>>,
    model: bool,
) -> (App, Arc<Mutex<MicScript>>, Arc<FakeJudge>) {
    let (mut app, script, _) = voice_app(tag, "open settings");
    if model {
        let store = app.voice.store.clone().unwrap();
        std::fs::create_dir_all(clew_voice::turn::dir(&store)).unwrap();
        std::fs::File::create(clew_voice::turn::path(&store))
            .unwrap()
            .set_len(clew_voice::turn::MODEL.bytes)
            .unwrap();
    }
    let judge = Arc::new(FakeJudge {
        answers: Mutex::new(answers),
        ..FakeJudge::default()
    });
    app.voice.turn.judges = Some(judge.clone());
    app.voice.reset_for_test();
    (app, script, judge)
}

/// The microphone has been quiet `quiet` seconds since speech: a tick.
fn quiet_for(app: &mut App, script: &Arc<Mutex<MicScript>>, quiet: f32) -> Task<Message> {
    script.lock().unwrap().silence = Some(quiet);
    app.update(Message::Voice(VoiceMsg::Tick))
}

/// Whether the turn was ended: what was said is being worked out.
fn transcribing(app: &App) -> bool {
    app.voice.transcribing()
}

/// A turn that sounds finished ends listening as the pause does without
/// the model, and no sooner, however sure the model is — nor at the
/// verdict. It ended it after 0.8 s, and the model is as sure of half the
/// pauses people make mid-sentence: one that long cut the speaker off,
/// which the pause waited out without the model never did. The model hears
/// the last of what was said.
#[test]
fn a_finished_turn_ends_listening_no_sooner() {
    use crate::app::turn::{AHEAD_AFTER, DONE, HOLD_FOR, JUDGE_AFTER, wait_for};
    let (mut app, script, judge) = turn_app("turn-finished", vec![Ok(0.99)], true);
    assert!(
        quiet_for(&mut app, &script, 0.1).units() == 0,
        "too short to judge"
    );
    assert!(judge.asked.lock().unwrap().is_empty());
    let task = quiet_for(&mut app, &script, JUDGE_AFTER + 0.05);
    assert!(app.voice.is_listening(), "listening while it is judged");
    for message in run_task(task) {
        let _ = app.update(message);
    }
    assert_eq!(*judge.asked.lock().unwrap(), [spoken().len()]);
    assert!(
        app.voice.is_listening() && !transcribing(&app),
        "ended by the verdict alone, a third of a second into the pause"
    );
    for quiet in [0.85, 1.0, END_SILENCE - 0.05] {
        let _ = quiet_for(&mut app, &script, quiet);
        assert!(
            app.voice.is_listening() && !transcribing(&app),
            "ended {quiet} s into the pause, sooner than without the model"
        );
        assert_eq!(script.lock().unwrap().taken, 0, "{quiet}");
    }
    let _ = quiet_for(&mut app, &script, END_SILENCE + 0.01);
    assert!(transcribing(&app), "a finished turn ends listening");
    assert_eq!(script.lock().unwrap().taken, 1);
    // How long a pause is waited out, by what the model heard.
    assert_eq!(wait_for(None), END_SILENCE);
    assert_eq!(wait_for(Some(DONE - 0.01)), HOLD_FOR);
    assert_eq!(wait_for(Some(DONE)), END_SILENCE);
    assert_eq!(wait_for(Some(1.0)), END_SILENCE);
    const { assert!(JUDGE_AFTER < AHEAD_AFTER && AHEAD_AFTER < END_SILENCE && END_SILENCE < HOLD_FOR) };
}

/// What was said so far is worked out while the pause after it is waited
/// out, the microphone listening on: when the pause ends it, what was
/// heard is acted on at once — or as soon as it is worked out — and not
/// worked out again. Waited for first, a pause as long as it is without
/// Smart Turn cost a wait after every command.
#[test]
fn what_was_said_is_worked_out_while_its_pause_is_waited_out() {
    use crate::app::turn::AHEAD_AFTER;
    let listening = |tag: &str| {
        let (mut app, script, hears) = voice_app(tag, "open the call graph");
        let _ = app.update(Message::Voice(VoiceMsg::Toggle));
        (app, script, hears)
    };
    let worked_out = |hears: &Hears| hears.hints.lock().unwrap().len();
    let feed = |app: &mut App, task: Task<Message>| {
        for message in run_task(task) {
            let _ = app.update(message);
        }
    };

    // Worked out before the pause ends: acted on as it ends.
    let (mut app, script, hears) = listening("ahead-ready");
    assert_eq!(
        quiet_for(&mut app, &script, AHEAD_AFTER - 0.1).units(),
        0,
        "a breath"
    );
    let ahead = quiet_for(&mut app, &script, AHEAD_AFTER + 0.05);
    assert!(app.voice.is_listening() && !transcribing(&app));
    feed(&mut app, ahead);
    assert_eq!(worked_out(&hears), 1, "worked out ahead");
    assert_eq!(app.proj.overlay, None, "done before the pause ended");
    assert!(app.voice.heard.is_none());
    assert_eq!(
        quiet_for(&mut app, &script, AHEAD_AFTER + 0.3).units(),
        0,
        "once a pause"
    );
    let end = quiet_for(&mut app, &script, END_SILENCE + 0.01);
    assert_eq!(script.lock().unwrap().taken, 1, "the pause ended it");
    assert_eq!(
        app.proj.overlay,
        Some(Overlay::ProjectCalls),
        "done as the pause ends: {}",
        app.status
    );
    script.lock().unwrap().silence = None;
    feed(&mut app, end);
    assert_eq!(worked_out(&hears), 1, "worked out again");
    assert!(!transcribing(&app) && app.voice.is_listening());

    // Still being worked out as the pause ends: done when it is, by that
    // run.
    let (mut app, script, hears) = listening("ahead-running");
    let ahead = quiet_for(&mut app, &script, AHEAD_AFTER + 0.05);
    let end = quiet_for(&mut app, &script, END_SILENCE + 0.01);
    assert!(transcribing(&app), "what was said is being worked out");
    assert_eq!(end.units(), 0, "by a second run");
    assert_eq!(app.proj.overlay, None);
    script.lock().unwrap().silence = None;
    feed(&mut app, ahead);
    assert_eq!(
        app.proj.overlay,
        Some(Overlay::ProjectCalls),
        "{}",
        app.status
    );
    assert_eq!(worked_out(&hears), 1);
    assert!(!transcribing(&app));

    // The speaker goes on before the pause ends: what was worked out was
    // half of what they said, and is dropped — all of it is worked out
    // when they have finished.
    let (mut app, script, hears) = listening("ahead-goes-on");
    let ahead = quiet_for(&mut app, &script, AHEAD_AFTER + 0.05);
    feed(&mut app, ahead);
    assert_eq!(worked_out(&hears), 1);
    let _ = quiet_for(&mut app, &script, 0.02);
    assert_eq!(app.proj.overlay, None);
    assert!(app.voice.heard.is_none() && !transcribing(&app));
    assert_eq!(script.lock().unwrap().taken, 0, "cut in two");
    let end = quiet_for(&mut app, &script, END_SILENCE + 0.01);
    assert_eq!(app.proj.overlay, None, "half of what was said was done");
    assert!(transcribing(&app));
    script.lock().unwrap().silence = None;
    feed(&mut app, end);
    assert_eq!(worked_out(&hears), 2, "all of it, worked out afresh");
    assert_eq!(
        app.proj.overlay,
        Some(Overlay::ProjectCalls),
        "{}",
        app.status
    );
    // And one still running as they go on is stopped: what it would have
    // heard is nothing's.
    let (mut app, script, hears) = listening("ahead-stopped");
    let ahead = quiet_for(&mut app, &script, AHEAD_AFTER + 0.05);
    let _ = quiet_for(&mut app, &script, 0.02);
    feed(&mut app, ahead);
    assert_eq!(worked_out(&hears), 0, "stopped before it ran");
    assert_eq!(app.proj.overlay, None);
    assert!(app.voice.heard.is_none() && !transcribing(&app));
}

/// A breath between two halves of a sentence, the first of which sounds
/// whole, does not end listening: the speaker goes on before the pause has
/// been waited out, and all of it is one thing said. The first half was
/// sent as the question, and the microphone — listening for one thing —
/// closed on the rest.
#[test]
fn a_breath_mid_sentence_does_not_end_listening() {
    use crate::app::turn::JUDGE_AFTER;
    let (mut app, script, judge) = turn_app("turn-breath", vec![Ok(0.97), Ok(0.97)], true);
    let task = quiet_for(&mut app, &script, JUDGE_AFTER + 0.05);
    for message in run_task(task) {
        let _ = app.update(message);
    }
    // A second of quiet, nearly, sure as the model is: still listening.
    let _ = quiet_for(&mut app, &script, 0.5);
    assert!(app.voice.is_listening() && !transcribing(&app));
    let _ = quiet_for(&mut app, &script, 0.95);
    assert!(app.voice.is_listening() && !transcribing(&app));
    // The speaker goes on, and stops: a pause of its own, judged afresh.
    let _ = quiet_for(&mut app, &script, 0.02);
    assert!(!transcribing(&app));
    assert_eq!(script.lock().unwrap().taken, 0, "cut in two");
    let task = quiet_for(&mut app, &script, JUDGE_AFTER + 0.05);
    for message in run_task(task) {
        let _ = app.update(message);
    }
    assert_eq!(judge.asked.lock().unwrap().len(), 2);
    let _ = quiet_for(&mut app, &script, END_SILENCE + 0.01);
    assert!(transcribing(&app));
    assert_eq!(script.lock().unwrap().taken, 1, "one thing said");
}

/// What was judged of a turn that has ended is not the next one's: the
/// microphone listening on, the next pause is judged for itself.
#[test]
fn the_next_turn_is_judged_for_itself() {
    use crate::app::turn::JUDGE_AFTER;
    let (mut app, script, judge) = turn_app("turn-next", vec![Ok(0.9), Ok(0.1)], true);
    let task = quiet_for(&mut app, &script, JUDGE_AFTER + 0.05);
    for message in run_task(task) {
        let _ = app.update(message);
    }
    let _ = quiet_for(&mut app, &script, END_SILENCE + 0.01);
    assert_eq!(script.lock().unwrap().taken, 1, "the first turn ended");
    assert!(app.voice.is_listening());
    // The next one's first pause, no shorter than the last: asked about.
    let task = quiet_for(&mut app, &script, JUDGE_AFTER + 0.1);
    assert_eq!(
        script.lock().unwrap().taken,
        1,
        "not ended by the last turn's verdict"
    );
    for message in run_task(task) {
        let _ = app.update(message);
    }
    assert_eq!(judge.asked.lock().unwrap().len(), 2);
    assert_eq!(script.lock().unwrap().taken, 1, "unfinished: waited for");
}

/// A turn that sounds unfinished — a pause to think — is waited through,
/// past the pause that ends listening without the model, up to its own.
#[test]
fn an_unfinished_turn_is_waited_through() {
    use crate::app::turn::{HOLD_FOR, JUDGE_AFTER};
    let (mut app, script, _) = turn_app("turn-unfinished", vec![Ok(0.1)], true);
    let task = quiet_for(&mut app, &script, JUDGE_AFTER + 0.05);
    for message in run_task(task) {
        let _ = app.update(message);
    }
    let _ = quiet_for(&mut app, &script, END_SILENCE + 0.1);
    assert!(app.voice.is_listening(), "an unfinished turn is waited for");
    let _ = quiet_for(&mut app, &script, HOLD_FOR - 0.1);
    assert!(app.voice.is_listening());
    let _ = quiet_for(&mut app, &script, HOLD_FOR);
    assert!(transcribing(&app), "and not for ever");
}

/// Speech coming back is a pause of its own when it stops again: judged
/// afresh. A judgement of the pause before it, landing late, changes
/// nothing.
#[test]
fn each_pause_is_judged_afresh() {
    use crate::app::turn::JUDGE_AFTER;
    let (mut app, script, judge) = turn_app("turn-afresh", vec![Ok(0.95), Ok(0.1), Ok(0.9)], true);
    // A pause judged finished — but speech comes back before the answer.
    let late = quiet_for(&mut app, &script, JUDGE_AFTER + 0.05);
    let _ = quiet_for(&mut app, &script, 0.02);
    for message in run_task(late) {
        let _ = app.update(message);
    }
    assert!(app.voice.is_listening(), "a judgement of a pause gone by");
    // The next pause: unfinished, then speech, then a finished one.
    let task = quiet_for(&mut app, &script, JUDGE_AFTER + 0.05);
    for message in run_task(task) {
        let _ = app.update(message);
    }
    assert!(app.voice.is_listening());
    let _ = quiet_for(&mut app, &script, 0.02);
    let task = quiet_for(&mut app, &script, JUDGE_AFTER + 0.05);
    for message in run_task(task) {
        let _ = app.update(message);
    }
    assert_eq!(judge.asked.lock().unwrap().len(), 3, "once a pause");
    let _ = quiet_for(&mut app, &script, END_SILENCE + 0.01);
    assert!(transcribing(&app));
}

/// A pause is judged once, however many ticks it lasts.
#[test]
fn a_pause_is_judged_once() {
    use crate::app::turn::JUDGE_AFTER;
    let (mut app, script, judge) = turn_app("turn-once", vec![Ok(0.2)], true);
    let first = quiet_for(&mut app, &script, JUDGE_AFTER + 0.01);
    let second = quiet_for(&mut app, &script, JUDGE_AFTER + 0.07);
    assert_eq!(second.units(), 0, "not asked again while it is judged");
    for message in run_task(first) {
        let _ = app.update(message);
    }
    let third = quiet_for(&mut app, &script, JUDGE_AFTER + 0.15);
    assert_eq!(third.units(), 0, "nor once it has been");
    assert_eq!(judge.asked.lock().unwrap().len(), 1);
}

/// Without the model, or when it cannot answer, a pause ends listening as
/// it always has.
#[test]
fn without_a_judgement_a_pause_ends_as_before() {
    use crate::app::turn::JUDGE_AFTER;
    // Not downloaded: nothing is asked.
    let (mut app, script, judge) = turn_app("turn-none", vec![Ok(0.9)], false);
    assert_eq!(quiet_for(&mut app, &script, JUDGE_AFTER + 0.05).units(), 0);
    assert!(app.voice.is_listening());
    let _ = quiet_for(&mut app, &script, END_SILENCE + 0.01);
    assert!(transcribing(&app));
    assert!(judge.asked.lock().unwrap().is_empty());
    assert_eq!(*judge.warmed.lock().unwrap(), 0, "no model to load");
    // It fails: the pause is waited out as without it.
    let (mut app, script, _) = turn_app("turn-fails", vec![Err("it broke".into())], true);
    let task = quiet_for(&mut app, &script, JUDGE_AFTER + 0.05);
    for message in run_task(task) {
        let _ = app.update(message);
    }
    let _ = quiet_for(&mut app, &script, END_SILENCE - 0.1);
    assert!(app.voice.is_listening());
    let _ = quiet_for(&mut app, &script, END_SILENCE + 0.01);
    assert!(transcribing(&app));
    // No `clew-speak` to run it: as without the model.
    let (mut app, script, _) = turn_app("turn-no-program", vec![Ok(0.9)], true);
    app.voice.turn.judges = None;
    assert_eq!(quiet_for(&mut app, &script, JUDGE_AFTER + 0.05).units(), 0);
    assert!(app.voice.is_listening());
}

/// Listening loads the model meanwhile, so the first pause is judged at
/// once.
#[test]
fn listening_loads_the_model() {
    let (_app, _script, judge) = turn_app("turn-warm", Vec::new(), true);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while *judge.warmed.lock().unwrap() == 0 && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(*judge.warmed.lock().unwrap(), 1);
}

/// A download of Smart Turn that is not it, held to its own cap.
fn junk_turn_fetch(
    _url: &str,
    max_bytes: u64,
    _cancel: &AtomicBool,
    sink: &mut dyn std::io::Write,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<u64, String> {
    assert_eq!(
        max_bytes,
        clew_voice::turn::MODEL.bytes,
        "the model's own cap"
    );
    std::thread::sleep(std::time::Duration::from_millis(200));
    sink.write_all(b"not the model")
        .map_err(|e| e.to_string())?;
    progress(13, Some(13));
    Ok(13)
}

/// Smart Turn comes unasked as the microphone is turned on, where what
/// runs it is here and it is not: checked against its size and checksum,
/// with nothing said of it either way — and one that did not come is not
/// fetched again at every press of the voice key.
#[test]
fn smart_turn_is_fetched_as_the_microphone_turns_on() {
    let (mut app, _script, _judge) = judged_app("turn-download", Vec::new(), false);
    let store = app.voice.store.clone().unwrap();
    app.voice.fetch = junk_turn_fetch;
    let task = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(app.voice.is_listening(), "{}", app.status);
    assert!(app.voice.turn.download.is_some(), "on its way");
    let listening = app.status.clone();
    assert!(!listening.contains("Smart Turn"), "{listening}");
    for message in run_task(task) {
        let _ = app.update(message);
    }
    assert!(app.voice.turn.download.is_none());
    let error = app.voice.turn.error.clone().unwrap();
    assert!(
        error.contains("does not match the published smart-turn-v3.2-cpu.onnx"),
        "{error}"
    );
    assert!(!clew_voice::turn::installed(&store));
    assert_eq!(app.status, listening, "nothing said of it");
    // Off and on again: not tried again.
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    app.voice.reset_for_test();
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(app.voice.is_listening(), "{}", app.status);
    assert!(app.voice.turn.download.is_none(), "it failed once already");
    // Here already, or with nothing to run it: nothing is fetched.
    let (mut app, _script, _judge) = judged_app("turn-download-here", Vec::new(), true);
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(app.voice.turn.download.is_none(), "it is here");
    let (mut app, _script, _judge) = judged_app("turn-download-no-runner", Vec::new(), false);
    app.voice.turn.judges = None;
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(app.voice.turn.download.is_none(), "nothing could run it");
}

/// Spoken again after a pause was sent to be judged, before any tick has
/// seen it: the answer that the pause finished a turn is about a pause that
/// is over, and listening goes on.
#[test]
fn speech_back_before_the_answer_keeps_listening() {
    use crate::app::turn::JUDGE_AFTER;
    let (mut app, script, _) = turn_app("turn-spoke-again", vec![Ok(0.95)], true);
    let task = quiet_for(&mut app, &script, JUDGE_AFTER + 0.05);
    script.lock().unwrap().silence = Some(0.03);
    for message in run_task(task) {
        let _ = app.update(message);
    }
    assert!(app.voice.is_listening(), "cut off mid-word");
}

/// A model being removed — in any window — judges nothing: a pause ends
/// as without it, whether the removal began before listening or during it.
#[test]
fn a_model_being_removed_judges_nothing() {
    use crate::app::turn::JUDGE_AFTER;
    use crate::app::voice::{Claim, ClaimedFor};
    let (mut app, script, judge) = turn_app("turn-removing", vec![Ok(0.9)], true);
    let store = app.voice.store.clone().unwrap();
    let removal = Claim::take(clew_voice::turn::path(&store), ClaimedFor::Removal).unwrap();
    assert_eq!(quiet_for(&mut app, &script, JUDGE_AFTER + 0.05).units(), 0);
    let _ = quiet_for(&mut app, &script, END_SILENCE + 0.01);
    assert!(transcribing(&app));
    // Begun before listening: not even loaded.
    app.voice.reset_for_test();
    script.lock().unwrap().silence = None;
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(app.turn_model().is_none());
    drop(removal);
    assert!(app.turn_model().is_some(), "here again once it is let go");
    assert!(judge.asked.lock().unwrap().is_empty());
}

/// L10: the voice key with the model chosen not on this computer says so,
/// and opens Settings → Voice: that there is no model at all only when
/// there is none — another one downloaded, it says which is missing and
/// that one that is here can be chosen.
#[test]
fn the_voice_key_says_which_model_is_missing() {
    let mut app = blank_app();
    let store = own_store(&mut app, "voice-key-missing");
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(!app.voice.is_listening());
    assert!(
        app.status.starts_with("Voice needs a speech model"),
        "{}",
        app.status
    );
    assert_eq!(app.settings.page, SettingsPage::Voice);
    let _ = app.update(Message::Settings(SettingsMsg::Close));
    // Base downloaded, Small still the one chosen.
    let base = clew_voice::models::find("base.en").unwrap();
    std::fs::create_dir_all(store.dir()).unwrap();
    std::fs::write(store.path(base), b"x").unwrap();
    app.voice.reset_for_test();
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(!app.voice.is_listening());
    assert_eq!(
        app.status,
        "Small isn't downloaded. Download it (190 MB) in Settings → Voice, or choose \
         one that is"
    );
    assert!(app.settings.open);
    assert_eq!(app.settings.page, SettingsPage::Voice);
}

/// The sentence that found nothing: the interface's language changed as
/// it is said — its name misheard — by the command the palette and the
/// agent run too. (Made, it would change every test's language: what it
/// makes is checked, not made.)
#[test]
fn the_apps_language_is_changed_as_it_is_said() {
    use crate::i18n::{Lang, LangPref};
    let app = blank_app();
    let settings = app.settings_choices();
    for said in [
        "change the app's language to frensh",
        "Change the app's language to French.",
        "switch to French",
    ] {
        let (s, c) = crate::app::choices::chosen(said, &settings).expect(said);
        let choice = &settings[s].choices[c];
        assert_eq!(choice.title, "Language: French", "{said:?}");
        assert!(
            matches!(
                choice.message,
                Message::Settings(SettingsMsg::SetLanguage(LangPref::Chosen(Lang::Fr)))
            ),
            "{said:?}: {:?}",
            choice.message
        );
    }
    // The palette lists it, for the keyboard and for the agent.
    let palette = app.palette_commands();
    let french = palette
        .iter()
        .find(|c| c.title == "Language: French")
        .expect("the palette offers the language");
    assert!(matches!(
        french.action,
        crate::app::palette::PaletteAction::Send(Message::Settings(SettingsMsg::SetLanguage(
            LangPref::Chosen(Lang::Fr)
        )))
    ));
    assert!(!french.costly(), "the agent runs it without asking");
}

/// A setting said is changed — the window's own, here, as the language
/// is every window's — and a switch is turned off and on by its name.
#[test]
fn a_setting_said_is_changed() {
    use crate::app::voice::ReadAloud;
    let (mut app, script, _) = voice_app("voice-setting", "");
    assert_eq!(app.voice.prefs.read_aloud, ReadAloud::Spoken);
    say_words(&mut app, &script, "Turn off read answers aloud.");
    assert_eq!(
        app.voice.prefs.read_aloud,
        ReadAloud::Never,
        "{}",
        app.status
    );
    assert_eq!(ran(&app), Some("Read Answers Aloud: Never"));
    say_words(&mut app, &script, "turn read answers aloud back on");
    assert_eq!(
        app.voice.prefs.read_aloud,
        ReadAloud::Always,
        "{}",
        app.status
    );
    say_words(&mut app, &script, "read answers aloud for spoken questions");
    assert_eq!(
        app.voice.prefs.read_aloud,
        ReadAloud::Spoken,
        "{}",
        app.status
    );
    say_words(&mut app, &script, "set the voice language to French");
    assert_eq!(
        app.voice.prefs.language.as_deref(),
        Some("fr"),
        "{}",
        app.status
    );
}

/// A dialog takes what is said as it takes the pointer: a note's words
/// typed into it, its Save said by name; Settings put away by "close".
#[test]
fn a_dialog_is_filled_and_answered_by_voice() {
    let (mut app, script, _) = voice_app("voice-dialog", "");
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let seed = vec![bookmarks::Bookmark {
        rel: "src/lib.rs".into(),
        line: 3,
        preview: "fn".into(),
        note: None,
    }];
    bookmarks::save(&root, &seed).unwrap();
    app.proj.bookmarks = bookmarks::load(&root);
    let _ = app.update(Message::Reading(ReadingMsg::LineNoteEdit(
        "src/lib.rs".into(),
        3,
    )));
    // What only opens as a yes does ("run …") is no answer to the
    // question on top: it is the note's words.
    say_words(&mut app, &script, "run the tests");
    assert!(app.proj.note_edit.is_some(), "{}", app.status);
    let _ = app.update(Message::Reading(ReadingMsg::LineNoteInput(String::new())));
    say_words(&mut app, &script, "Why this line matters.");
    say_words(&mut app, &script, "and what it returns");
    say_words(&mut app, &script, "Save");
    assert!(app.proj.note_edit.is_none(), "{}", app.status);
    assert_eq!(
        app.proj.bookmarks.first().and_then(|b| b.note.as_deref()),
        Some("Why this line matters and what it returns")
    );

    let _ = app.update(Message::Settings(SettingsMsg::Open));
    assert!(app.settings.open);
    say_words(&mut app, &script, "close");
    assert!(!app.settings.open, "{}", app.status);
    // Put away as Esc does, by a word no button of it carries.
    let _ = app.update(Message::Settings(SettingsMsg::Open));
    say_words(&mut app, &script, "never mind");
    assert!(!app.settings.open, "{}", app.status);
}

/// A row of the list in view is picked by its place in it, as it is
/// counted down the list.
#[test]
fn a_rows_place_in_the_list_picks_it() {
    let (mut app, script, _) = voice_app("voice-row", "");
    let _ = app.update(Message::Window(WindowMsg::SidebarTabPicked(
        SidebarTab::Files,
    )));
    // What both files' paths hold and no folder's does: a folder's row
    // opens no file.
    let _ = app.update(Message::Window(WindowMsg::FileFilterChanged(".".into())));
    let listed: Vec<String> = crate::ui::files_found(app.proj.project.as_ref().unwrap(), ".")
        .into_iter()
        .map(|f| f.rel.into_owned())
        .collect();
    assert!(listed.len() >= 2, "{listed:?}");
    say_words(&mut app, &script, "open the second one");
    assert_eq!(
        app.active_viewer().map(|v| v.rel.clone()),
        Some(listed[1].clone()),
        "{}",
        app.status
    );
    // Opened, a file may ask about its language's server: a question on
    // top takes what is said, and is answered so.
    if crate::ui::active_overlay(&app).is_some() {
        say_words(&mut app, &script, "not now");
        assert!(crate::ui::active_overlay(&app).is_none(), "{}", app.status);
    }
    say_words(&mut app, &script, "the first result");
    assert_eq!(
        app.active_viewer().map(|v| v.rel.clone()),
        Some(listed[0].clone()),
        "{}",
        app.status
    );
}

/// What undoes something waits for a yes when it is said — a word may
/// have been misheard — and a no leaves it.
#[test]
fn what_undoes_waits_for_a_yes() {
    let (mut app, script, _) = voice_app("voice-undoes", "");
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let seed = vec![bookmarks::Bookmark {
        rel: "src/lib.rs".into(),
        line: 3,
        preview: "fn".into(),
        note: None,
    }];
    bookmarks::save(&root, &seed).unwrap();
    app.proj.bookmarks = bookmarks::load(&root);
    let _ = app.update(Message::Window(WindowMsg::SidebarTabPicked(
        SidebarTab::Notes,
    )));
    say_words(&mut app, &script, "remove src/lib.rs 3");
    assert!(
        matches!(
            &app.voice.confirm,
            Some(crate::app::voice::Waiting::Press { .. })
        ),
        "{}",
        app.status
    );
    assert!(
        app.status
            .ends_with("? Say yes or no (heard “remove src/lib.rs 3”)"),
        "{}",
        app.status
    );
    assert_eq!(app.proj.bookmarks.len(), 1, "not before a yes");
    say_words(&mut app, &script, "no");
    assert_eq!(app.proj.bookmarks.len(), 1);
    say_words(&mut app, &script, "remove src/lib.rs 3");
    say_words(&mut app, &script, "yes");
    assert!(app.proj.bookmarks.is_empty(), "{}", app.status);
}

/// A yes said for the agent's question before its Allow can be pressed —
/// the card just came up, or is not all in view — is not sent to the
/// agent: it would read it as consent to what it said last. With no
/// question on screen, a yes answers what the agent asked in words, and
/// goes to it.
#[test]
fn a_yes_said_before_the_allow_can_be_pressed_is_not_asked() {
    use crate::app::model::{Approval, ApprovalKey, ApprovalOption};
    let (mut app, script, _) = voice_app("voice-yes-early", "");
    app.asking.delay = std::time::Duration::from_secs(60);
    app.ask_view = AskView::Compact;
    app.proj.ask_turns.push(crate::app::model::AskTurn {
        stream: 3,
        question: "tidy the imports".into(),
        streaming: true,
        ..Default::default()
    });
    let option = |id: &str, label: &str, allows: bool| ApprovalOption {
        id: id.into(),
        label: label.into(),
        allows,
        always: false,
    };
    app.proj.ask_turns[0].extras.approvals.push(Approval {
        key: ApprovalKey::Mcp { call: 1 },
        mark: None,
        title: "files wants to write".into(),
        detail: String::new(),
        options: vec![
            option("allow", "Allow", true),
            ApprovalOption {
                always: true,
                ..option("always", "Always allow", true)
            },
            option("deny", "Decline", false),
            ApprovalOption {
                always: true,
                ..option("reject_always", "Always reject", false)
            },
        ],
    });
    // Said as a yes, by its name, a sentence apart, with the window not
    // in front: each waits, and nothing goes to Ask.
    let held = |app: &mut App, script: &Arc<Mutex<MicScript>>, said: &str| {
        say_words(app, script, said);
        assert!(
            app.proj.ask_queue.is_empty(),
            "{said}: {:?}",
            app.proj.ask_queue
        );
        assert!(
            app.proj.ask_input.is_empty(),
            "{said}: {}",
            app.proj.ask_input
        );
        assert_eq!(app.proj.ask_turns.len(), 1);
        assert!(
            app.status.starts_with("Too soon to answer"),
            "{said}: {}",
            app.status
        );
        assert!(
            app.proj.ask_turns[0].extras.approvals.len() == 1,
            "{said}: not answered"
        );
    };
    // The Allow waits for voice alone: the palette and the keys never
    // see it.
    assert!(
        crate::ui::heard::gather_heard(&app)
            .iter()
            .any(|t| t.waiting.is_some() && t.shown == "Allow")
    );
    assert!(
        crate::ui::heard::gather(&app)
            .iter()
            .all(|t| t.waiting.is_none())
    );
    held(&mut app, &script, "Yes.");
    held(&mut app, &script, "Allow");
    held(&mut app, &script, "Yes. Go ahead.");
    app.window_focused = false;
    app.asking.delay = std::time::Duration::ZERO;
    held(&mut app, &script, "Yes.");
    app.window_focused = true;
    app.asking.delay = std::time::Duration::from_secs(60);
    // The tour over the card: its Allow is not offered at all — the yes
    // waits all the same.
    app.tutorial = Some(0);
    held(&mut app, &script, "Yes.");
    held(&mut app, &script, "Always allow");
    say_words(&mut app, &script, "Yes?");
    assert!(app.proj.ask_input.is_empty(), "{}", app.proj.ask_input);
    assert!(app.status.starts_with("To answer, say"), "{}", app.status);
    app.tutorial = None;
    // Settings over the card, which is otherwise ready: covered, it waits.
    app.asking.delay = std::time::Duration::ZERO;
    app.settings.open = true;
    held(&mut app, &script, "Yes.");
    app.settings.open = false;
    // Ready, a yes or a no with more said after it answers nothing — and
    // is not sent to Ask: told to say it on its own.
    app.asking.delay = std::time::Duration::ZERO;
    // Whatever opens with a yes or a no — an answer with more, an
    // answer's own phrasing, words meant for the agent after — waits for
    // the question to be answered first, plainly; asked, too.
    for said in [
        "Yes, and run the tests too.",
        "No, use the other file.",
        "Allow it.",
        "Go ahead and run it.",
        "Okay, why do you need that file?",
        "Don't touch the tests.",
    ] {
        say_words(&mut app, &script, said);
        assert!(
            app.proj.ask_input.is_empty(),
            "{said}: {}",
            app.proj.ask_input
        );
        assert!(app.proj.ask_queue.is_empty(), "{said}");
        assert!(
            app.status
                .starts_with("A question is waiting. Answer it first with a plain “yes” or “no”."),
            "{said}: {}",
            app.status
        );
    }
    assert_eq!(app.proj.ask_turns[0].extras.approvals.len(), 1);
    // Asked, not answered: held, and told to say it plainly.
    for said in ["Allow?", "Yes?", "Always allow?"] {
        say_words(&mut app, &script, said);
        assert!(
            app.proj.ask_input.is_empty(),
            "{said}: {}",
            app.proj.ask_input
        );
        assert!(
            app.status.starts_with("To answer, say"),
            "{said}: {}",
            app.status
        );
    }
    assert_eq!(
        app.proj.ask_turns[0].extras.approvals.len(),
        1,
        "not allowed"
    );
    app.proj.ask_input.clear();
    app.asking.delay = std::time::Duration::from_secs(60);
    // What declines is taken at once, the Allow still waiting — said as a
    // question too: it allows nothing.
    say_words(&mut app, &script, "Always reject?");
    assert!(
        app.status.starts_with("“Always reject?” →"),
        "{}",
        app.status
    );
    // No question on screen: the yes answers the agent in words, and goes
    // to Ask (kept in its input here, with no key to ask with).
    app.proj.ask_turns[0].extras.approvals.clear();
    say_words(&mut app, &script, "Yes.");
    assert_eq!(
        app.voice.heard.as_ref().map(|h| &h.outcome),
        Some(&HeardOutcome::Asked),
        "{}",
        app.status
    );
    assert_eq!(app.proj.ask_input, "Yes.");
}

/// A question waiting where its answers are not drawn — the project's
/// sheet or the connect sheet under Settings, an approval in an Ask put
/// away, its answer a page further — holds a yes said for it, and its
/// answers' own words, as one in view does: none goes to Ask. Held, an
/// approval put away comes back into view, to be read and answered. What
/// a dialog on top asks for itself — a note's words, its Save, said as a
/// question too — is its own.
#[test]
fn a_yes_for_a_question_not_drawn_is_held() {
    use crate::app::model::{Approval, ApprovalKey, ApprovalOption};
    let (mut app, script, _) = voice_app("voice-yes-undrawn", "");
    app.asking.delay = std::time::Duration::from_secs(60);
    let held = |app: &mut App, script: &Arc<Mutex<MicScript>>, said: &str| {
        say_words(app, script, said);
        assert!(
            app.proj.ask_queue.is_empty(),
            "{said}: {:?}",
            app.proj.ask_queue
        );
        assert!(
            app.proj.ask_input.is_empty(),
            "{said}: {}",
            app.proj.ask_input
        );
        assert!(
            app.status.starts_with("Too soon to answer"),
            "{said}: {}",
            app.status
        );
    };
    // The project's sheet, under the Settings its "Add an API Key…" opened.
    let root = app.proj.project.as_ref().unwrap().root.clone();
    app.pending_consent = Some(root.clone());
    app.settings.open = true;
    for said in ["Yes.", "Open Without Setup"] {
        held(&mut app, &script, said);
    }
    assert_eq!(app.pending_consent.as_ref(), Some(&root), "not answered");
    app.settings.open = false;
    app.pending_consent = None;
    // The connect sheet asking to trust a host, under Settings.
    let trust = || crate::ConnectUi {
        stage: crate::ConnectStage::TrustHost {
            target: crate::backend::connect::ConnTarget::Ssh {
                label: "root@devbox".into(),
                args: vec!["root@devbox".into()],
            },
            reason: "devbox is not a known host".into(),
            key: crate::backend::connect::ScannedHostKey {
                host: "devbox".into(),
                line: "devbox ssh-ed25519 AAAA".into(),
                kind: "ED25519".into(),
                fingerprint: "SHA256:abc".into(),
            },
        },
        ..crate::ConnectUi::default()
    };
    app.connect = Some(trust());
    app.settings.open = true;
    for said in ["Yes.", "Trust and Connect"] {
        held(&mut app, &script, said);
    }
    assert!(
        matches!(
            app.connect.as_ref().map(|c| &c.stage),
            Some(crate::ConnectStage::TrustHost { .. })
        ),
        "not trusted"
    );
    app.settings.open = false;
    app.connect = None;
    // An approval in an Ask put away, the answer named a page further.
    app.ask_view = AskView::Hidden;
    app.proj.ask_turns.push(crate::app::model::AskTurn {
        stream: 3,
        question: "tidy the imports".into(),
        streaming: true,
        ..Default::default()
    });
    let option = |id: &str, label: &str, allows: bool| ApprovalOption {
        id: id.into(),
        label: label.into(),
        allows,
        always: false,
    };
    app.proj.ask_turns[0].extras.approvals.push(Approval {
        key: ApprovalKey::Mcp { call: 1 },
        mark: None,
        title: "files wants to read".into(),
        detail: String::new(),
        options: vec![
            option("once", "Allow", true),
            option("session", "Allow for this session", true),
            option("folder", "Allow in this folder", true),
            ApprovalOption {
                always: true,
                ..option("always", "Always allow read_file", true)
            },
            option("deny", "Decline", false),
            ApprovalOption {
                always: true,
                ..option("reject_always", "Always reject", false)
            },
        ],
    });
    assert_eq!(
        crate::ui::shown_answers(&app.proj.ask_turns[0].extras.approvals[0].options, 0).1,
        2,
        "the always a page further"
    );
    // A yes, a no, an answer by name — one that declines too: each waits
    // for the question, and brings it into view.
    // A decline asked is held as not yet read, not told to be said
    // plainly: once in view it is taken, asked or not.
    for said in ["Yes.", "No.", "Always reject", "No?", "Decline?"] {
        app.hide_ask();
        held(&mut app, &script, said);
        assert!(app.ask_view.is_open(), "{said}: not brought into view");
    }
    // Named a page further: the card turns to it.
    app.hide_ask();
    held(&mut app, &script, "Always allow read_file");
    assert!(app.ask_view.is_open(), "the question brought into view");
    let approval = crate::app::model::Question::Approval {
        stream: 3,
        key: ApprovalKey::Mcp { call: 1 },
    };
    assert_eq!(app.asking.answers_page, Some((approval.clone(), 1)));
    // Brought into view behind another question put first — the connect
    // sheet's, on top.
    app.hide_ask();
    app.asking.answers_page = None;
    app.connect = Some(trust());
    held(&mut app, &script, "Always allow read_file");
    assert!(app.ask_view.is_open(), "the approval not brought into view");
    assert_eq!(app.asking.answers_page, Some((approval, 1)));
    app.connect = None;
    assert_eq!(app.proj.ask_turns[0].extras.approvals.len(), 1);
    // A note over the window, the approval still waiting in Ask put away:
    // the note takes its words, and its Save — asked or not.
    app.hide_ask();
    let seed = vec![bookmarks::Bookmark {
        rel: "src/lib.rs".into(),
        line: 3,
        preview: "fn".into(),
        note: None,
    }];
    bookmarks::save(&root, &seed).unwrap();
    app.proj.bookmarks = bookmarks::load(&root);
    let _ = app.update(Message::Reading(ReadingMsg::LineNoteEdit(
        "src/lib.rs".into(),
        3,
    )));
    say_words(&mut app, &script, "Why this line matters.");
    say_words(&mut app, &script, "Save?");
    assert!(app.proj.note_edit.is_none(), "{}", app.status);
    assert_eq!(
        app.proj.bookmarks.first().and_then(|b| b.note.as_deref()),
        Some("Why this line matters")
    );
    assert!(app.proj.ask_input.is_empty(), "{}", app.proj.ask_input);
    assert_eq!(app.proj.ask_turns[0].extras.approvals.len(), 1);
    // In view, read, on its page: said again, it answers.
    app.reveal_ask();
    app.asking.delay = std::time::Duration::ZERO;
    say_words(&mut app, &script, "Always allow read_file");
    assert!(
        app.proj.ask_turns[0].extras.approvals.is_empty(),
        "{}",
        app.status
    );
    assert!(app.proj.ask_input.is_empty(), "{}", app.proj.ask_input);
}

/// The setup sheet's main button, said — or a yes — before it can be
/// pressed, is held with the reason it gives under it or where the pointer
/// rests, not sent on to Ask behind the sheet: Apply while the project is
/// checked, or with nothing to do; a first open's Open while the project
/// is checked, however long it has been read.
#[test]
fn a_button_said_before_it_can_be_pressed_says_why() {
    use crate::app::setup::{Census, ProjectSetup, SetupMode};
    let (mut app, script, _) = voice_app("voice-setup-looking", "");
    let root = app.proj.project.as_ref().unwrap().root.clone();
    app.setup = Some(ProjectSetup {
        language: "English".into(),
        mode: SetupMode::Manage,
        root: root.clone(),
        servers: true,
        servers_declined: false,
        explain: false,
        no_code: false,
        census: None,
    });
    let held = |app: &mut App, script: &Arc<Mutex<MicScript>>, said: &str, why: &str| {
        say_words(app, script, said);
        assert_eq!(app.status, why, "{said}");
        assert!(
            app.proj.ask_input.is_empty(),
            "{said}: {}",
            app.proj.ask_input
        );
        assert!(app.proj.ask_queue.is_empty(), "{said}");
        assert!(app.setup.is_some(), "{said}: the sheet went");
    };
    for said in ["Apply", "Yes."] {
        held(&mut app, &script, said, "Ready once the project is checked");
    }
    app.setup.as_mut().unwrap().census = Some(Census {
        servers: Vec::new(),
        calls: Some(40),
        left: None,
        nodes: 0,
    });
    held(
        &mut app,
        &script,
        "Apply",
        "The language servers are already set up.",
    );
    // A first open's sheet, read long since, the look still on its way.
    app.asking.delay = std::time::Duration::ZERO;
    app.pending_consent = Some(root.clone());
    let setup = app.setup.as_mut().unwrap();
    setup.mode = SetupMode::Open;
    setup.census = None;
    for said in ["Open", "Yes."] {
        held(&mut app, &script, said, "Ready once the project is checked");
    }
    assert_eq!(app.pending_consent.as_ref(), Some(&root), "not answered");
}

/// What allows, said as a question, is pressed when no question waits —
/// its ask wants a plain answer only while one does — and a dialog's main
/// button that answers none (Update now) is pressed said so too.
#[test]
fn a_main_button_said_as_a_question_is_pressed_with_no_question_waiting() {
    use crate::ui::heard::{Answer, Layer};
    let mut app = blank_app();
    let targets = [
        crate::ui::heard::Target {
            allows: true,
            ..on_screen("Allow", Message::Noop, Layer::Overlay, Some(Answer::Yes))
        },
        on_screen("Update Now", Message::Noop, Layer::Overlay, None),
    ];
    assert!(app.question_pending().is_none());
    assert!(app.heard_on_screen("Allow?", &targets, true).is_some());
    assert!(app.status.ends_with("→ Allow"), "{}", app.status);
    assert!(app.heard_on_screen("Update now?", &targets, true).is_some());
    assert!(app.status.ends_with("→ Update Now"), "{}", app.status);
}

/// A plain yes or no a question has no answer for — a card whose only way
/// to decline is "Always reject" — and a word that also puts away what is
/// on top ("cancel"), said to a question waiting, are told to name the
/// answer: said again, the one would be held again, the other would close
/// the question. Named, it answers.
#[test]
fn a_no_the_question_has_no_answer_for_asks_for_its_words() {
    use crate::app::model::{Approval, ApprovalKey, ApprovalOption};
    let (mut app, script, _) = voice_app("voice-no-by-name", "");
    app.asking.delay = std::time::Duration::ZERO;
    app.ask_view = AskView::Compact;
    app.proj.ask_turns.push(crate::app::model::AskTurn {
        stream: 4,
        question: "clean up".into(),
        streaming: true,
        ..Default::default()
    });
    let approval = |call| Approval {
        key: ApprovalKey::Mcp { call },
        mark: None,
        title: "files wants to delete".into(),
        detail: String::new(),
        options: vec![
            ApprovalOption {
                id: "allow_once".into(),
                label: "Allow".into(),
                allows: true,
                always: false,
            },
            ApprovalOption {
                id: "reject_always".into(),
                label: "Always reject".into(),
                allows: false,
                always: true,
            },
        ],
    };
    app.proj.ask_turns[0].extras.approvals.push(approval(1));
    let by_name = |app: &mut App, script: &Arc<Mutex<MicScript>>, said: &str| {
        say_words(app, script, said);
        assert!(
            app.status
                .starts_with("To choose an answer, say the words on its button"),
            "{said}: {}",
            app.status
        );
        assert!(app.proj.ask_input.is_empty(), "{said}");
        assert_eq!(app.proj.ask_turns[0].extras.approvals.len(), 1, "{said}");
    };
    by_name(&mut app, &script, "No.");
    // More said after it: no plain "no" to answer with first either.
    by_name(&mut app, &script, "No, not that one.");
    say_words(&mut app, &script, "Always reject");
    assert!(
        app.proj.ask_turns[0].extras.approvals.is_empty(),
        "{}",
        app.status
    );
    // A card with a Decline, put away: with nothing else left for "cancel"
    // to put away (as Esc would, a page over the code first), it brings
    // the question back — and asks for its words, not the Decline's: said
    // again, it would close the card.
    let mut declines = approval(2);
    declines.options.push(ApprovalOption {
        id: "deny".into(),
        label: "Decline".into(),
        allows: false,
        always: false,
    });
    app.proj.ask_turns[0].extras.approvals.push(declines);
    app.hide_ask();
    for _ in 0..3 {
        say_words(&mut app, &script, "Cancel.");
        if !app.status.ends_with("→ Closed") {
            break;
        }
    }
    assert!(
        app.status
            .starts_with("To choose an answer, say the words on its button"),
        "{}",
        app.status
    );
    assert!(app.ask_view.is_open(), "the question not brought into view");
    assert!(app.proj.ask_input.is_empty());
    say_words(&mut app, &script, "Decline");
    assert!(
        app.proj.ask_turns[0].extras.approvals.is_empty(),
        "{}",
        app.status
    );
    // An agent's own name for declining that also puts away ("Cancel"):
    // put away, the card is brought back by it, and said again it is that
    // answer, not Ask put away once more.
    // An "always" answer, given by its words alone, too.
    let mut cancels = approval(3);
    cancels.options[1] = ApprovalOption {
        id: "reject".into(),
        label: "Cancel".into(),
        allows: false,
        always: true,
    };
    app.proj.ask_turns[0].extras.approvals.push(cancels);
    app.hide_ask();
    for _ in 0..3 {
        say_words(&mut app, &script, "Cancel.");
        if !app.status.ends_with("→ Closed") {
            break;
        }
    }
    assert!(
        app.status.starts_with("Too soon to answer"),
        "{}",
        app.status
    );
    assert!(app.ask_view.is_open(), "the question not brought into view");
    say_words(&mut app, &script, "Cancel.");
    assert!(
        app.proj.ask_turns[0].extras.approvals.is_empty(),
        "{}",
        app.status
    );
    assert!(app.ask_view.is_open(), "Ask put away instead");
}

/// A target of the window, as `ui::heard` offers one.
fn on_screen(
    title: &str,
    message: Message,
    layer: crate::ui::heard::Layer,
    answer: Option<crate::ui::heard::Answer>,
) -> crate::ui::heard::Target {
    crate::ui::heard::Target {
        title: title.into(),
        shown: title.into(),
        message,
        layer,
        row: None,
        answer,
        typing: None,
        waiting: None,
        allows: false,
    }
}

/// What is on top is put away by its name, as Esc does: "close the call
/// graph" went to Ask, a question about the call graph, and the graph
/// stayed. A question naming it still goes there.
#[test]
fn what_is_on_top_is_closed_by_its_name() {
    let (mut app, script, _) = voice_app("voice-close-named", "");
    let _ = app.update(Message::Graph(GraphMsg::OpenOverlay(Overlay::ProjectCalls)));
    assert!(matches!(
        crate::ui::active_overlay(&app),
        Some(crate::ui::ActiveOverlay::Graph(Overlay::ProjectCalls))
    ));
    say_words(&mut app, &script, "Close the call graph.");
    assert!(crate::ui::active_overlay(&app).is_none(), "{}", app.status);
    assert_eq!(ran(&app), Some("Closed"));
    assert!(
        app.proj.ask_input.is_empty(),
        "asked: {}",
        app.proj.ask_input
    );

    let _ = app.update(Message::Settings(SettingsMsg::Open));
    say_words(&mut app, &script, "close settings");
    assert!(!app.settings.open, "{}", app.status);
}

/// "Never mind" and "cancel" put away what is on top: they answer a
/// question only when it is the one on top — a dialog — never a card in
/// Ask the reader was not looking at, which "no" still answers.
#[test]
fn a_word_that_closes_answers_only_the_question_on_top() {
    use crate::ui::heard::{Answer, Layer};
    let mut app = blank_app();
    let deny = |layer| {
        on_screen(
            "Deny",
            Message::Window(WindowMsg::OpenShortcuts),
            layer,
            Some(Answer::No),
        )
    };
    let card = [deny(Layer::Ask)];
    assert!(app.heard_on_screen("never mind", &card, true).is_none());
    assert!(!app.status.contains("Deny"), "{}", app.status);
    assert!(app.heard_on_screen("no", &card, true).is_some());
    assert!(app.status.contains("Deny"), "{}", app.status);
    app.status.clear();
    let dialog = [deny(Layer::Overlay)];
    assert!(app.heard_on_screen("never mind", &dialog, true).is_some());
    assert!(app.status.contains("Deny"), "{}", app.status);
    // An agent's answer called "Cancel": what Esc takes first — a
    // drop-down, the find bar, Ask's menu of sessions — goes first, the
    // answer left alone; said again, with nothing left but Ask itself to
    // put away, it is that answer.
    // An update's download shows its own "Cancel": the card's is still
    // the card's.
    let cancel = [
        on_screen(
            "Cancel",
            Message::Ask(AskMsg::Approve {
                stream: 1,
                key: crate::app::model::ApprovalKey::Mcp { call: 1 },
                option: "reject".into(),
            }),
            Layer::Ask,
            Some(Answer::No),
        ),
        on_screen("Cancel", Message::Noop, Layer::Window, None),
    ];
    // Whatever else is up put away first, as Esc would.
    for _ in 0..10 {
        if app.heard_on_screen("cancel", &[], true).is_none() {
            break;
        }
    }
    // A drop-down open in a dialog: put away before the dialog's own
    // Cancel is pressed for it — and jump mode's codes, before all.
    let picker = || crate::app::pickers::Picker {
        key: 1,
        picks: Vec::new(),
        at: 0,
        chosen: None,
        stays: false,
        owner: None,
        built: 0,
    };
    let dialog = [on_screen(
        "Cancel",
        Message::Window(WindowMsg::OpenShortcuts),
        Layer::Overlay,
        Some(Answer::No),
    )];
    app.jump = Some(String::new());
    app.picker = Some(picker());
    assert!(app.heard_on_screen("cancel", &dialog, true).is_some());
    assert!(app.jump.is_none() && app.picker.is_some(), "{}", app.status);
    assert!(app.heard_on_screen("cancel", &dialog, true).is_some());
    assert!(app.picker.is_none(), "{}", app.status);
    assert!(app.status.ends_with("→ Closed"), "{}", app.status);
    app.ask_view = AskView::Compact;
    // The agent's question, waiting: the card drawn as `cancel` holds.
    app.proj.ask_turns.push(crate::app::model::AskTurn {
        stream: 1,
        question: "tidy the imports".into(),
        streaming: true,
        ..Default::default()
    });
    app.proj.ask_turns[0]
        .extras
        .approvals
        .push(crate::app::model::Approval {
            key: crate::app::model::ApprovalKey::Mcp { call: 1 },
            mark: None,
            title: "files wants to write".into(),
            detail: String::new(),
            options: vec![crate::app::model::ApprovalOption {
                id: "reject".into(),
                label: "Cancel".into(),
                allows: false,
                always: false,
            }],
        });
    app.proj.find.open = true;
    app.ask_sessions_menu = true;
    app.picker = Some(picker());
    assert!(app.heard_on_screen("cancel", &cancel, true).is_some());
    assert!(app.picker.is_none(), "{}", app.status);
    assert!(app.proj.find.open, "the drop-down goes before the find bar");
    assert!(app.status.ends_with("→ Closed"), "{}", app.status);
    assert!(app.heard_on_screen("cancel", &cancel, true).is_some());
    assert!(!app.proj.find.open, "{}", app.status);
    assert!(app.status.ends_with("→ Closed"), "{}", app.status);
    assert!(app.heard_on_screen("cancel", &cancel, true).is_some());
    assert!(!app.ask_sessions_menu, "{}", app.status);
    assert!(app.status.ends_with("→ Closed"), "{}", app.status);
    assert!(app.ask_view.is_open(), "the card put away with its menu");
    assert!(app.heard_on_screen("cancel", &cancel, true).is_some());
    assert!(app.status.ends_with("→ Cancel"), "{}", app.status);
    assert!(app.ask_view.is_open(), "Ask put away instead");
}

/// Said to a dialog with a field and a list — the command bar — a row's
/// place opens that row; it is not typed into the field.
#[test]
fn a_rows_place_said_to_the_command_bar_opens_it() {
    use crate::ui::heard::Layer;
    let mut app = blank_app();
    let mut targets = vec![crate::ui::heard::Target {
        typing: Some((String::new(), |q| {
            Message::Nav(NavMsg::FinderQueryChanged(q))
        })),
        ..on_screen("", Message::Noop, Layer::Overlay, None)
    }];
    for i in 1..=3 {
        targets.push(crate::ui::heard::Target {
            row: Some((1, i)),
            ..on_screen(
                &format!("file{i}.rs"),
                Message::Window(WindowMsg::OpenShortcuts),
                Layer::Overlay,
                None,
            )
        });
    }
    assert!(
        app.heard_on_screen("the second one", &targets, true)
            .is_some()
    );
    assert!(app.status.contains("file2.rs"), "{}", app.status);
    assert!(!app.status.contains("Typed"), "{}", app.status);
}

/// A button that costs something, pressed by a word that may have been
/// misheard, waits for a yes as the command said does — Explain, here —
/// but the answer to a question asked is pressed: it was asked already.
#[test]
fn a_costly_button_said_waits_for_a_yes() {
    use crate::ui::heard::{Answer, Layer};
    let mut app = blank_app();
    let explain = Message::Editor(EditorMsg::RunAction(crate::keymap::Action::ExplainAll));
    let targets = [on_screen(
        "Explain All",
        explain.clone(),
        Layer::Window,
        None,
    )];
    assert!(
        app.heard_on_screen("explain all", &targets, false)
            .is_some()
    );
    assert!(
        matches!(
            &app.voice.confirm,
            Some(crate::app::voice::Waiting::Press { .. })
        ),
        "{}",
        app.status
    );
    app.voice.confirm = None;
    let asked = [on_screen(
        "Explain All",
        explain,
        Layer::Overlay,
        Some(Answer::Yes),
    )];
    assert!(app.heard_on_screen("explain all", &asked, true).is_some());
    assert!(app.voice.confirm.is_none(), "an answer is asked again");
    // What only shows, or stops spending, is pressed at once: a variable
    // opened, an explain pass stopped. Stopping the program asks, as
    // starting it does — a misheard word would end the session.
    for (title, message, asks) in [
        ("total", Message::Debug(DebugMsg::ToggleVar(7)), false),
        (
            "Stop Explaining",
            Message::Explain(ExplainMsg::Cancel),
            false,
        ),
        ("Stop", Message::Debug(DebugMsg::Stop), true),
    ] {
        let mut app = blank_app();
        let targets = [on_screen(title, message, Layer::Window, None)];
        assert!(
            app.heard_on_screen(&title.to_lowercase(), &targets, false)
                .is_some()
        );
        assert_eq!(app.voice.confirm.is_some(), asks, "{title}");
    }
}

/// The model's provider, picked with Settings shut — said, or run from
/// the command bar — is kept, as picked on its page and closed, when it
/// has a key of its own: here, its variable's. Without one, its page opens
/// to ask for it and nothing is saved meanwhile. A key kept for another
/// provider is never carried to it — it would be sent there.
#[test]
fn a_provider_picked_with_settings_shut_is_kept_with_its_own_key() {
    use crate::llm::{Config, Provider};
    let data = test_dir("voice-provider-shut");
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&data).unwrap();
    let _env = data_dir_override(&data);
    let _keys = EnvVars::new()
        .remove("ANTHROPIC_API_KEY")
        .remove("OPENAI_API_KEY")
        .remove("DEEPSEEK_API_KEY");
    Config::from_parts(
        Provider::Anthropic,
        "sk-ant-SECRET".into(),
        String::new(),
        String::new(),
    )
    .save()
    .unwrap();
    let mut app = blank_app();
    // Typing in Ask, say, as it was said.
    app.code_focused = false;
    assert!(!app.settings.open);
    // OpenAI, with no key of its own: its page asks for one.
    let _ = app.update(Message::Settings(SettingsMsg::ProviderPicked(
        Provider::OpenAI,
    )));
    assert!(app.settings.open, "{}", app.status);
    assert_eq!(app.settings.page, SettingsPage::LanguageModel);
    assert_eq!(app.settings.key, "", "Anthropic's key, offered to OpenAI");
    assert!(app.status.contains("OpenAI"), "{}", app.status);
    assert_eq!(Config::current_or_default().provider, Provider::Anthropic);
    // Back to the provider it opened on: its own key again.
    let _ = app.update(Message::Settings(SettingsMsg::ProviderPicked(
        Provider::Anthropic,
    )));
    assert_eq!(app.settings.key, "sk-ant-SECRET");
    let _ = app.update(Message::Settings(SettingsMsg::Close));
    assert_eq!(Config::stored_key(), "sk-ant-SECRET");
    // OpenAI's own key in its variable: kept at once, Settings shut, the
    // keyboard where it was — and Anthropic's key not written for it.
    app.code_focused = false;
    let _openai = EnvVars::new().set("OPENAI_API_KEY", "sk-openai-ENV");
    let _ = app.update(Message::Settings(SettingsMsg::ProviderPicked(
        Provider::OpenAI,
    )));
    assert!(!app.settings.open, "{}", app.status);
    let kept = Config::current_or_default();
    assert_eq!(kept.provider, Provider::OpenAI);
    assert_eq!(kept.api_key, "sk-openai-ENV");
    assert_eq!(Config::stored_key(), "");
    assert!(!app.code_focused, "the keyboard went to the code");
}

/// Picked with Settings shut, a page's own pick with nothing to keep
/// asked of it — embeddings made here, their model not downloaded —
/// opens the page on what it needs.
#[test]
fn embeddings_picked_with_settings_shut_ask_for_what_they_need() {
    let data = test_dir("voice-embed-shut");
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&data).unwrap();
    let _env = data_dir_override(&data);
    let _keys = EnvVars::new().remove("OPENAI_API_KEY");
    let mut app = blank_app();
    let here = !clew_core::embed::Config::stored_here();
    let _ = app.update(Message::Settings(SettingsMsg::EmbedHere(here)));
    if here && clew_core::embed::local::installed() {
        return;
    }
    assert!(app.settings.open, "{}", app.status);
    assert_eq!(app.settings.page, SettingsPage::Embeddings);
    assert_eq!(
        clew_core::embed::Config::stored_here(),
        !here,
        "nothing saved"
    );
}

/// What is on screen is the reader's to press by voice, never the agent's:
/// a question's answers are no palette command.
#[test]
fn what_is_on_screen_is_not_the_agents() {
    let mut app = blank_app();
    let _ = app.update(Message::Settings(SettingsMsg::OpenAt(SettingsPage::Voice)));
    let targets = crate::ui::heard::gather(&app);
    assert!(
        targets.iter().any(|t| t.title.starts_with("Download")),
        "{:?}",
        targets.iter().map(|t| &t.title).collect::<Vec<_>>()
    );
    // A switch by its name and state, and a picker's every choice.
    for title in [
        "Start Listening When You Say “Hey, Clew”: Off",
        "Start Listening When You Say “Hey, Clew”: On",
        "1.25×",
    ] {
        assert!(targets.iter().any(|t| t.title == title), "{title}");
    }
    // Each model's Download named with it, as every model has one.
    assert!(
        targets
            .iter()
            .any(|t| t.title.starts_with("Download") && t.title.ends_with(": Large Turbo")),
        "{:?}",
        targets.iter().map(|t| &t.title).collect::<Vec<_>>()
    );
    let palette = app.palette_commands();
    assert!(!palette.iter().any(|c| c.title.starts_with("Download")));
}

// ---- Waiting for "Hey, Clew" (`app::wake`) ----

/// A keyword spotter that hears the phrase in the `call`th piece it is
/// handed once loaded (counting from 1; 0: never), and keeps what it was
/// asked.
#[derive(Default)]
struct Spots {
    call: Mutex<usize>,
    loaded: AtomicBool,
    pieces: Mutex<Vec<usize>>,
    warmed: Mutex<usize>,
    resets: Mutex<usize>,
    stops: Mutex<usize>,
    /// What loading it fails with, once.
    fail: Mutex<Option<String>>,
    /// What hearing fails with, once.
    broken: Mutex<Option<String>>,
}

impl crate::app::wake::Waking for Spots {
    fn warm(&self, _dir: &Path) -> Result<(), String> {
        use std::sync::atomic::Ordering::Relaxed;
        *self.warmed.lock().unwrap() += 1;
        if let Some(e) = self.fail.lock().unwrap().take() {
            return Err(e);
        }
        self.loaded.store(true, Relaxed);
        Ok(())
    }
    fn hear(&self, _dir: &Path, samples: &[f32]) -> Result<Option<bool>, String> {
        use std::sync::atomic::Ordering::Relaxed;
        if !self.loaded.load(Relaxed) {
            return Ok(None);
        }
        // Let go of as it fails, as `Spotters` lets go of one: started
        // again at the next step.
        if let Some(e) = self.broken.lock().unwrap().take() {
            self.loaded.store(false, Relaxed);
            return Err(e);
        }
        let mut pieces = self.pieces.lock().unwrap();
        pieces.push(samples.len());
        Ok(Some(pieces.len() == *self.call.lock().unwrap()))
    }
    fn reset(&self) {
        *self.resets.lock().unwrap() += 1;
    }
    fn stop(&self) {
        use std::sync::atomic::Ordering::Relaxed;
        *self.stops.lock().unwrap() += 1;
        self.loaded.store(false, Relaxed);
    }
}

/// Put the keyword spotter's files where they are looked for, each of its
/// size: it is "downloaded".
fn install_wake(store: &clew_voice::models::Store) {
    let dir = clew_voice::wake::dir(store);
    std::fs::create_dir_all(&dir).unwrap();
    for file in clew_voice::wake::MODEL.files {
        std::fs::File::create(dir.join(file.name))
            .unwrap()
            .set_len(file.bytes)
            .unwrap();
    }
}

/// What [`wake_app`] makes: the turn to wait — first, so that it is let go
/// of last — the app, its microphone, its recognizer and its spotter.
type Waiter = (
    std::sync::MutexGuard<'static, ()>,
    App,
    Arc<Mutex<MicScript>>,
    Arc<Hears>,
    Arc<Spots>,
);

/// The turn at waiting for the wake phrase ([`crate::app::wake::TEST_TURN`]),
/// taken after this test's share of the environment — always in that
/// order. A test that waits twice keeps its share past its first turn, so
/// the turn taken first deadlocked the suite: this test waiting for the turn
/// with its share, the turn's holder waiting for a share behind a writer,
/// and the writer waiting for this test's share to go.
fn wake_turn() -> std::sync::MutexGuard<'static, ()> {
    super::env_share();
    crate::app::wake::TEST_TURN
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// [`voice_app`] with the keyword spotter downloaded, heard by a spotter
/// that hears the phrase in its `call`th piece — and waiting for it turned
/// on.
fn wake_app(tag: &str, words: &str, call: usize) -> Waiter {
    let turn = wake_turn();
    let (mut app, script, hears) = voice_app(tag, words);
    install_wake(app.voice.store.as_ref().unwrap());
    let spots = Arc::new(Spots {
        call: Mutex::new(call),
        ..Spots::default()
    });
    app.voice.wake.spotters = Some(spots.clone());
    let _ = app.update(Message::Voice(VoiceMsg::SetWake(true)));
    assert!(app.voice.wake.is_waiting(), "{}", app.status);
    assert!(app.status.contains("Hey, Clew"), "{}", app.status);
    (turn, app, script, hears, spots)
}

/// One step of waiting, as its subscription takes one, and what the window
/// is told of it handed to it: whether it was told anything.
fn wait_step(app: &mut App) -> bool {
    let Some(wait) = app.voice.wake.wait().cloned() else {
        return false;
    };
    let Some(told) = crate::app::wake::told(wait.id, wait.step()) else {
        return false;
    };
    let task = app.update(Message::Voice(told));
    for message in run_task(task) {
        let _ = app.update(message);
    }
    true
}

/// Clew's voice, as far as a test needs: playing, never done.
struct Playing;

impl crate::app::speech::Playing for Playing {
    fn play(&self, _samples: &[f32], _rate: u32) {}
    fn rate(&self) -> u32 {
        1000
    }
    fn queued_seconds(&self) -> f32 {
        1.0
    }
    fn played(&self) -> u64 {
        0
    }
    fn take_rest(&self) -> (Vec<f32>, u32) {
        (Vec::new(), 1000)
    }
    fn idle(&self) -> bool {
        false
    }
    fn level(&self) -> f32 {
        0.3
    }
    fn error(&self) -> Option<String> {
        None
    }
    fn pause(&self) {}
    fn resume(&self) {}
}

/// Clew's voice with all it was given played: its speaker open, and
/// silent.
struct Played;

impl crate::app::speech::Playing for Played {
    fn play(&self, _samples: &[f32], _rate: u32) {}
    fn rate(&self) -> u32 {
        1000
    }
    fn queued_seconds(&self) -> f32 {
        0.0
    }
    fn played(&self) -> u64 {
        0
    }
    fn take_rest(&self) -> (Vec<f32>, u32) {
        (Vec::new(), 1000)
    }
    fn idle(&self) -> bool {
        true
    }
    fn level(&self) -> f32 {
        0.0
    }
    fn error(&self) -> Option<String> {
        None
    }
    fn pause(&self) {}
    fn resume(&self) {}
}

/// "Hey, Clew": the spotter, loaded at the first step, hears it — and the
/// microphone that waited listens, the moment before the phrase kept, so
/// that what was said in one breath with it is heard whole; the name is
/// not what was asked.
#[test]
fn hey_clew_starts_listening_with_the_microphone_that_waited() {
    let (_turn, mut app, script, hears, spots) =
        wake_app("wake-called", "Hey, Clew, open the call graph.", 2);
    assert!(!app.voice.mic_on && !app.voice.is_listening());
    assert!(!wait_step(&mut app), "loading");
    assert_eq!(*spots.warmed.lock().unwrap(), 1);
    assert_eq!(*spots.resets.lock().unwrap(), 1, "begun afresh");
    assert!(!wait_step(&mut app), "the first piece is not the phrase");
    let wait = app.voice.wake.wait().cloned().unwrap();
    assert_eq!(wait.step(), crate::app::wake::Step::Called, "the second is");
    // Told: nothing more is taken from the microphone meanwhile.
    let taken = script.lock().unwrap().taken;
    assert_eq!(wait.step(), crate::app::wake::Step::Nothing);
    assert_eq!(script.lock().unwrap().taken, taken);
    // What an earlier waiting heard is nobody's.
    let _ = app.update(Message::Voice(VoiceMsg::Called(wait.id - 1)));
    assert!(!app.voice.mic_on && app.voice.wake.is_waiting());
    let _ = app.update(Message::Voice(VoiceMsg::Called(wait.id)));
    assert_eq!(spots.pieces.lock().unwrap().len(), 2);
    assert!(app.voice.mic_on && app.voice.is_listening());
    assert!(!app.voice.wake.is_waiting());
    assert!(!script.lock().unwrap().stopped, "the same microphone");
    assert_eq!(
        *spots.resets.lock().unwrap(),
        1,
        "not on the window's thread"
    );
    assert!(app.status.starts_with("Listening"), "{}", app.status);
    // The last moments waited through — as far back as the phrase is
    // looked for — before what is said next.
    let lead = app.voice.wake.lead.clone().unwrap();
    assert_eq!(lead.rate, 16_000);
    assert_eq!(lead.samples, spoken().repeat(2));
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    for message in run_task(task) {
        let _ = app.update(message);
    }
    let mut whole = lead.samples;
    whole.extend(spoken());
    let heard = clew_voice::audio::prepare(&whole, 16_000).unwrap().len();
    assert_eq!(*hears.heard_audio.lock().unwrap(), heard);
    assert!(app.voice.wake.lead.is_none(), "kept for that one alone");
    // Whisper was told the name, to spell it so; "Hey, Clew" is not part
    // of the command.
    assert!(
        hears.hints.lock().unwrap()[0]
            .trim_end_matches('.')
            .split(", ")
            .any(|word| word == "Clew"),
        "the name, on its own"
    );
    assert_eq!(app.proj.overlay, Some(Overlay::ProjectCalls));
    assert_eq!(
        app.voice.heard.as_ref().map(|h| h.text.as_str()),
        Some("open the call graph.")
    );
}

/// What only sounds like the phrase — "Hey, cool" — may wake the spotter;
/// what is then heard with it holds no "Clew", and was not said to Clew:
/// nothing of it is asked or run, and the microphone waits for the name
/// again. Nothing written down at all is no sign either way: it listens on.
#[test]
fn a_call_without_the_name_is_no_call() {
    let (turn, mut app, script, hears, _) =
        wake_app("wake-not-named", "Hey cool, it works now.", 1);
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app), "the spotter took it for the call");
    assert!(app.voice.is_listening());
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    // More said meanwhile, waiting to be worked out: worked out on its
    // own — no call either.
    let _ = app.update(Message::Voice(VoiceMsg::Tick));
    assert_eq!(app.voice.queued(), 1);
    settle(&mut app, task);
    assert_eq!(hears.hints.lock().unwrap().len(), 2);
    assert!(!app.voice.transcribing());
    assert!(app.proj.ask_input.is_empty(), "{:?}", app.proj.ask_input);
    assert!(app.proj.ask_turns.is_empty());
    assert!(app.voice.heard.is_none());
    assert!(!app.voice.mic_on && !app.voice.is_listening());
    assert!(app.voice.wake.is_waiting(), "{}", app.status);
    assert!(
        !script.lock().unwrap().stopped,
        "the microphone kept to wait"
    );
    assert_eq!(app.status, "Didn't hear “Clew”. Waiting for “Hey, Clew”");
    drop(app);
    drop(turn);
    // Nothing written down: listening goes on — and what is said next
    // decides.
    let (turn, mut app, script, _, _) = wake_app("wake-not-written", "", 1);
    app.voice.transcriber = Arc::new(InTurn(Mutex::new(
        ["", "Open settings."].map(String::from).into(),
    )));
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    for message in run_task(task) {
        let _ = app.update(message);
    }
    assert!(app.voice.is_listening());
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    for message in run_task(task) {
        let _ = app.update(message);
    }
    assert!(!app.settings.open, "no call: nothing done");
    assert!(app.voice.wake.is_waiting(), "{}", app.status);
    drop(app);
    drop(turn);
    // What was said after a call that was none — the spotter not listening
    // meanwhile — is a call still, its name in it.
    let (turn, mut app, script, _, _) = wake_app("wake-called-after", "", 1);
    app.voice.transcriber = Arc::new(InTurn(Mutex::new(
        ["Hey cool, it works now.", "Hey, Clew, open settings."]
            .map(String::from)
            .into(),
    )));
    app.voice.speech.speak_for_test(Box::new(Playing), 0.3);
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    let _ = app.update(Message::Voice(VoiceMsg::Tick));
    settle(&mut app, task);
    assert_eq!(
        app.voice
            .heard
            .as_ref()
            .map(|h| (h.text.as_str(), &h.outcome)),
        Some(("open settings.", &HeardOutcome::Ran("Settings".into())))
    );
    assert!(
        app.voice.mic_on && app.voice.is_listening(),
        "listening again, for the call"
    );
    assert!(!app.voice.speech.is_speaking(), "Clew stopped for the call");
    drop(app);
    drop(turn);
    // "Bye, Clew" said after it: listening, already ended, is not begun
    // again — nor Clew stopped.
    let (turn, mut app, script, _, _) = wake_app("wake-bye-after", "", 1);
    app.voice.transcriber = Arc::new(InTurn(Mutex::new(
        ["Hey cool, it works now.", "Bye, Clew."]
            .map(String::from)
            .into(),
    )));
    app.voice.speech.speak_for_test(Box::new(Playing), 0.3);
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    let _ = app.update(Message::Voice(VoiceMsg::Tick));
    settle(&mut app, task);
    assert!(
        !app.voice.mic_on && app.voice.wake.is_waiting(),
        "{}",
        app.status
    );
    assert!(app.voice.speech.is_speaking(), "Clew goes on");
    assert_eq!(
        app.status,
        "Stopped listening. Say “Hey, Clew” to start again"
    );
    drop(app);
    drop(turn);
    // Waiting not begun again — it failed: the status says why.
    let (turn, mut app, script, _, _) =
        wake_app("wake-not-named-failed", "Hey cool, it works now.", 1);
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    app.voice.wake.failed = Some("the spotter could not load".into());
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    settle(&mut app, task);
    assert_eq!(
        app.status,
        "Stopped waiting for “Hey, Clew”: the spotter could not load"
    );
    drop(app);
    drop(turn);
    // A call proven: what was said after it, waiting to be worked out
    // meanwhile, is said to Clew — its name not needed.
    let (turn, mut app, script, _, _) = wake_app("wake-proven-queue", "", 1);
    app.voice.transcriber = Arc::new(InTurn(Mutex::new(
        ["Hey, Clew.", "Open settings."].map(String::from).into(),
    )));
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    let _ = app.update(Message::Voice(VoiceMsg::Tick));
    assert_eq!(app.voice.queued(), 1);
    settle(&mut app, task);
    assert!(app.settings.open, "{}", app.status);
    assert!(app.voice.mic_on);
    drop(app);
    drop(turn);
    // Proven by what was said after the call, what was said before its
    // name there is not what was asked.
    let (turn, mut app, script, _, _) = wake_app("wake-proven-later", "", 1);
    app.voice.transcriber = Arc::new(InTurn(Mutex::new(
        ["", "Sorry. Hey Clew, open settings."]
            .map(String::from)
            .into(),
    )));
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    settle(&mut app, task);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    settle(&mut app, task);
    assert!(app.settings.open, "{}", app.status);
    assert_eq!(
        app.voice.heard.as_ref().map(|h| h.text.as_str()),
        Some("open settings.")
    );
    drop(app);
    drop(turn);
}

/// The call heard, then nothing for a while: what was heard with it is
/// worked out on its own — not let go of with the quiet after it — and
/// proves it or not. No call: nothing said later is done. A call: what
/// is said later is.
#[test]
fn a_call_alone_is_proven_by_itself() {
    // A moment: far less than the while after which the quiet is let go.
    let quiet = |app: &mut App| {
        if let VoicePhase::Listening { since, .. } = &mut app.voice.phase {
            *since -= std::time::Duration::from_secs_f32(crate::app::wake::CALL_QUIET + 0.1);
        }
        let task = app.update(Message::Voice(VoiceMsg::Tick));
        for message in run_task(task) {
            let _ = app.update(message);
        }
    };
    let (turn, mut app, _, hears, _) = wake_app("wake-alone-not", "Hey, cool!", 1);
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    quiet(&mut app);
    assert_eq!(
        hears.hints.lock().unwrap().len(),
        1,
        "worked out on its own"
    );
    assert!(
        !app.voice.mic_on && app.voice.wake.is_waiting(),
        "{}",
        app.status
    );
    drop(app);
    drop(turn);
    let (turn, mut app, script, _, _) = wake_app("wake-alone-called", "", 1);
    app.voice.transcriber = Arc::new(InTurn(Mutex::new(
        ["Hey, Clew.", "Open settings."].map(String::from).into(),
    )));
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    quiet(&mut app);
    assert!(app.voice.is_listening(), "{}", app.status);
    assert_eq!(app.voice.wake.unproven, None, "proven");
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    for message in run_task(task) {
        let _ = app.update(message);
    }
    assert!(app.settings.open, "said to Clew");
    drop(app);
    drop(turn);
}

/// A call's words worked out once listening began anew — the voice key
/// pressed meanwhile: what they let go of is only what was said after the
/// call, not the listening begun since.
#[test]
fn a_late_no_call_leaves_listening_begun_since() {
    let (_turn, mut app, script, _, _) = wake_app("wake-late-no", "Hey cool, it works now.", 1);
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    script.lock().unwrap().silence = None;
    app.voice.forget_last_press();
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(!app.voice.mic_on);
    app.voice.forget_last_press();
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(app.voice.mic_on && app.voice.is_listening());
    let status = app.status.clone();
    for message in run_task(task) {
        let _ = app.update(message);
    }
    assert!(
        app.voice.mic_on && app.voice.is_listening(),
        "{}",
        app.status
    );
    assert_eq!(app.status, status);
    assert!(app.proj.ask_turns.is_empty(), "the call's words not done");
}

/// Clew called by its name and nothing else, while listening: nothing is
/// asked.
#[test]
fn clews_name_alone_asks_nothing() {
    let (mut app, script, _) = voice_app("wake-name-alone", "Hey, Clew.");
    say(&mut app, &script);
    assert!(app.voice.heard.is_none());
    assert!(app.proj.ask_input.is_empty());
    assert!(app.voice.is_listening());
}

/// "Bye, Clew": called by its name, the microphone waits for it again —
/// the one that listened, kept open; the pill says it stopped listening.
/// Not called by it, "Bye, Clew" turns the microphone off. "Stop
/// listening" and "Talk" — the microphone button's labels, and the voice
/// key's — are not how it is said: they do not stop it.
#[test]
fn bye_clew_waits_for_its_name_again() {
    let (_turn, mut app, script, _, _) = wake_app("wake-bye", "Bye, Clew!", 1);
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    assert!(app.voice.is_listening());
    app.voice.confirm = Some(crate::app::voice::Waiting::Command("Settings".into()));
    let opened = script.lock().unwrap().opened;
    let taken = script.lock().unwrap().taken;
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    script.lock().unwrap().silence = None;
    for message in run_task(task) {
        let _ = app.update(message);
    }
    assert!(!app.voice.mic_on && !app.voice.is_listening());
    assert!(app.voice.wake.is_waiting(), "{}", app.status);
    assert!(
        app.voice.confirm.is_none(),
        "what waited for a yes put away"
    );
    assert!(!script.lock().unwrap().stopped, "the microphone kept");
    assert_eq!(script.lock().unwrap().opened, opened, "no other opened");
    // What it heard while it listened — after what was said — is not what
    // it waits through: let go of as it begins to wait.
    assert_eq!(script.lock().unwrap().taken, taken + 2);
    assert!(app.status.contains("Hey, Clew"), "{}", app.status);
    assert_eq!(
        app.voice.heard.as_ref().map(|h| &h.outcome),
        Some(&HeardOutcome::Ran("Stop Listening".into()))
    );
    drop(app);
    let (mut app, script, _) = voice_app("wake-bye-off", "Bye, Clew.");
    say(&mut app, &script);
    assert!(!app.voice.mic_on && !app.voice.is_listening());
    assert!(!app.voice.wake.is_waiting());
    assert!(script.lock().unwrap().stopped, "closed");
    drop(app);
    // Nor the button's label: it says what does, and asks nothing.
    let (mut app, script, _) = voice_app("wake-stop-listening", "Stop listening.");
    say(&mut app, &script);
    assert!(app.voice.mic_on && !script.lock().unwrap().stopped);
    assert_eq!(app.status, "Say “Bye, Clew” to stop listening");
    assert_eq!(
        app.voice.heard.as_ref().map(|h| &h.outcome),
        Some(&HeardOutcome::Failed(
            "Say “Bye, Clew” to stop listening".into()
        ))
    );
    assert!(app.proj.ask_turns.is_empty(), "nothing asked");
    drop(app);
    // Nor the voice key's "Talk" — not where the command bar lists it
    // either.
    for listed in [false, true] {
        let (mut app, script, _) = voice_app("wake-talk", "Talk.");
        if listed {
            let _ = app.update(key_press(
                keyboard::Key::Character("p".into()),
                keyboard::Modifiers::COMMAND | keyboard::Modifiers::SHIFT,
            ));
            let _ = app.update(Message::Nav(NavMsg::FinderQueryChanged(">talk".into())));
            assert!(
                crate::ui::heard::gather(&app)
                    .iter()
                    .any(|t| matches!(&t.message, Message::Nav(NavMsg::PaletteRun(title)) if title == "Talk")),
                "the bar lists it"
            );
        }
        say(&mut app, &script);
        assert!(app.voice.mic_on, "{listed} {:?}", app.voice.heard);
        assert!(!script.lock().unwrap().stopped, "{listed}");
        // The bar open, it is typed into its field, as any word that is
        // none of what it lists.
        let outcome = app.voice.heard.as_ref().map(|h| &h.outcome);
        if listed {
            assert_eq!(outcome, Some(&HeardOutcome::Ran("Typed".into())));
            assert_eq!(app.proj.finder.query, ">talk Talk");
        } else {
            assert!(
                !matches!(outcome, Some(HeardOutcome::Ran(_))),
                "{outcome:?}"
            );
        }
    }
}

/// Called by its name, Clew listens on, one thing said after another —
/// each ended by Smart Turn as soon as it hears the turn finished, and
/// done as it ends — until "Bye, Clew", when it waits for its name again.
#[test]
fn called_by_name_it_listens_turn_by_turn_until_bye_clew() {
    use crate::app::turn::JUDGE_AFTER;
    /// `task` run, and what each of its messages returns, `depth` deep.
    fn pump(app: &mut App, task: Task<Message>, depth: usize) {
        if depth == 0 {
            return;
        }
        for message in run_task(task) {
            let next = app.update(message);
            pump(app, next, depth - 1);
        }
    }
    let (_turn, mut app, script, _, _) = wake_app("wake-session", "", 1);
    app.voice.transcriber = Arc::new(InTurn(Mutex::new(
        [
            "Hey, Clew, open the call graph.",
            "Open settings.",
            "Bye, Clew.",
        ]
        .map(String::from)
        .into(),
    )));
    // Smart Turn downloaded, hearing each turn finished.
    let store = app.voice.store.clone().unwrap();
    std::fs::create_dir_all(clew_voice::turn::dir(&store)).unwrap();
    std::fs::File::create(clew_voice::turn::path(&store))
        .unwrap()
        .set_len(clew_voice::turn::MODEL.bytes)
        .unwrap();
    let judge = Arc::new(FakeJudge {
        answers: Mutex::new(vec![Ok(0.9), Ok(0.9), Ok(0.9)]),
        ..FakeJudge::default()
    });
    app.voice.turn.judges = Some(judge.clone());
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app), "called");
    assert!(app.voice.mic_on && app.voice.is_listening());
    // Something said, then a pause Smart Turn is asked about: a finished
    // turn ends it once the pause has been waited out, before the pause
    // that ends one without Smart Turn.
    let say = |app: &mut App| {
        script.lock().unwrap().silence = None;
        let _ = app.update(Message::Voice(VoiceMsg::Tick));
        let task = quiet_for(app, &script, JUDGE_AFTER + 0.05);
        pump(app, task, 4);
        let task = quiet_for(app, &script, END_SILENCE + 0.01);
        pump(app, task, 4);
    };
    say(&mut app);
    assert_eq!(app.proj.overlay, Some(Overlay::ProjectCalls));
    assert!(
        app.voice.mic_on && app.voice.is_listening(),
        "it listens on: {}",
        app.status
    );
    say(&mut app);
    assert!(app.settings.open, "{:?}", app.voice.heard);
    assert!(
        app.voice.mic_on && app.voice.is_listening(),
        "it listens on: {}",
        app.status
    );
    say(&mut app);
    assert!(!app.voice.mic_on && !app.voice.is_listening());
    assert!(app.voice.wake.is_waiting(), "{}", app.status);
    assert_eq!(
        judge.asked.lock().unwrap().len(),
        3,
        "each turn ended by Smart Turn"
    );
}

/// The voice key, while the microphone waits: it listens — with that
/// microphone — but what was heard before the press is not what is said
/// now. Pressed again, it waits again.
#[test]
fn the_voice_key_while_waiting_listens_with_that_microphone() {
    let (_turn, mut app, script, _, _) = wake_app("wake-key", "open settings", 0);
    assert!(!wait_step(&mut app));
    assert!(!wait_step(&mut app));
    let taken = script.lock().unwrap().taken;
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(app.voice.is_listening());
    assert!(!app.voice.wake.is_waiting());
    assert!(!script.lock().unwrap().stopped);
    assert!(app.voice.wake.lead.is_none());
    // Nor what the microphone still held, not yet handed on: let go of.
    assert_eq!(script.lock().unwrap().taken, taken + 1);
    app.voice.forget_last_press();
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(!app.voice.mic_on && app.voice.wake.is_waiting());
    assert!(!script.lock().unwrap().stopped);
}

/// Listening, called by its name, with nothing said for a while — Clew
/// quiet and nothing on its way: it waits for its name again. Anything
/// going on keeps it listening, and so does not having been called by it.
#[test]
fn listening_with_nothing_said_waits_for_the_name_again() {
    use crate::app::wake::IDLE;
    let long_ago = || std::time::Instant::now() - IDLE - std::time::Duration::from_secs(1);
    // What is heard with a call holds the name, as listening hears it.
    let (_turn, mut app, script, _, _) = wake_app("wake-idle", "Hey, Clew, open settings", 1);
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    let _ = app.update(Message::Voice(VoiceMsg::Tick));
    assert!(app.voice.is_listening(), "a moment is no while");
    // Speech being heard keeps it listening.
    app.voice.wake.last_said = long_ago();
    script.lock().unwrap().silence = Some(0.2);
    let _ = app.update(Message::Voice(VoiceMsg::Tick));
    assert!(app.voice.is_listening());
    assert!(app.voice.wake.last_said.elapsed() < IDLE, "kept from now");
    script.lock().unwrap().silence = None;
    // So does Clew speaking, and an answer being written.
    app.voice.speech.speak_for_test(Box::new(Playing), 0.3);
    app.voice.wake.last_said = long_ago();
    let _ = app.update(Message::Voice(VoiceMsg::Tick));
    assert!(app.voice.is_listening());
    app.stop_speaking();
    app.proj.asking = true;
    app.voice.wake.last_said = long_ago();
    let _ = app.update(Message::Voice(VoiceMsg::Tick));
    assert!(app.voice.is_listening());
    app.proj.asking = false;
    // So does what was said being worked out.
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    script.lock().unwrap().silence = None;
    app.voice.wake.last_said = long_ago();
    let _ = app.update(Message::Voice(VoiceMsg::Tick));
    assert!(app.voice.is_listening());
    for message in run_task(task) {
        let _ = app.update(message);
    }
    let _ = app.update(Message::Settings(SettingsMsg::Close));
    app.voice.wake.last_said = long_ago();
    let _ = app.update(Message::Voice(VoiceMsg::Tick));
    assert!(!app.voice.mic_on && app.voice.wake.is_waiting());
    assert!(app.status.contains("Hey, Clew"), "{}", app.status);
    // Turned on by the key, not called: it listens until turned off.
    app.voice.forget_last_press();
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    app.voice.wake.last_said = long_ago();
    let _ = app.update(Message::Voice(VoiceMsg::Tick));
    assert!(app.voice.is_listening());
    app.voice.forget_last_press();
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(app.voice.wake.is_waiting());
    // Turned on by the key, waiting turned off: it listens on.
    let _ = app.update(Message::Voice(VoiceMsg::SetWake(false)));
    assert!(!app.voice.wake.is_waiting());
    assert!(script.lock().unwrap().stopped, "the microphone closed");
    script.lock().unwrap().stopped = false;
    app.voice.forget_last_press();
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    app.voice.wake.last_said = long_ago();
    let _ = app.update(Message::Voice(VoiceMsg::Tick));
    assert!(app.voice.is_listening());
    // Turned on while it listens: it listens on, and waits once it stops.
    let _ = app.update(Message::Voice(VoiceMsg::SetWake(true)));
    assert!(app.voice.is_listening() && !app.voice.wake.is_waiting());
}

/// A call heard while Clew speaks holds it, until what was said with the
/// call is heard: its name in it, Clew stops; not — another's words —
/// Clew goes on where it was.
#[test]
fn clew_goes_on_after_what_was_no_call() {
    for (words, call) in [
        ("Hey, cool, it works now.", false),
        ("Hey, Clew, open settings.", true),
    ] {
        let (turn, mut app, script, _, _) = wake_app("wake-hold", words, 1);
        app.voice.speech.speak_for_test(Box::new(Playing), 0.3);
        assert!(!wait_step(&mut app));
        assert!(wait_step(&mut app));
        assert!(app.voice.speech.held(), "held, not stopped");
        assert!(app.voice.speech.is_speaking());
        script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
        let task = app.update(Message::Voice(VoiceMsg::Tick));
        for message in run_task(task) {
            let _ = app.update(message);
        }
        assert!(!app.voice.speech.held(), "{words}");
        assert_eq!(app.voice.speech.is_speaking(), !call, "{words}");
        assert_eq!(app.settings.open, call, "{words}");
        assert_eq!(app.voice.mic_on, call, "{words}");
        drop(app);
        drop(turn);
    }
}

/// What is said after "Bye, Clew" — to someone else in the room — is not
/// done: listening ended with the goodbye.
#[test]
fn what_is_said_after_bye_clew_is_not_done() {
    let (mut app, script, _) = voice_app("voice-bye-then", "");
    app.voice.transcriber = Arc::new(InTurn(Mutex::new(
        ["Bye, Clew.", "Open settings.", "Open the call graph."]
            .map(String::from)
            .into(),
    )));
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(app.voice.is_listening());
    // The goodbye, then words waiting to be worked out, then words still
    // being said.
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    let _ = app.update(Message::Voice(VoiceMsg::Tick));
    script.lock().unwrap().silence = Some(0.2);
    settle(&mut app, task);
    assert!(!app.voice.mic_on);
    assert!(!app.settings.open, "{}", app.status);
    assert_ne!(
        app.proj.overlay,
        Some(Overlay::ProjectCalls),
        "{}",
        app.status
    );
    assert_eq!(app.voice.queued(), 0);
}

/// A call given up on, then proven by "Hey, Clew, stop listening" said
/// next: listening begins again for it — and Clew, reading, goes on, as
/// that only gets the hint.
#[test]
fn stop_listening_after_a_given_up_call_lets_clew_go_on() {
    let (_turn, mut app, script, _, _) = wake_app("wake-given-up-label", "", 1);
    app.voice.transcriber = Arc::new(InTurn(Mutex::new(
        ["Hey cool, it works now.", "Hey, Clew, stop listening."]
            .map(String::from)
            .into(),
    )));
    app.voice.speech.speak_for_test(Box::new(Playing), 0.3);
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    let _ = app.update(Message::Voice(VoiceMsg::Tick));
    settle(&mut app, task);
    assert!(app.voice.speech.is_speaking(), "{}", app.status);
    assert!(app.voice.mic_on && app.voice.is_listening());
}

/// A call given up on, named after all, then "Bye, Clew" — all said
/// before any of it was worked out: listening begun again for the call is
/// the one the goodbye ends.
#[test]
fn bye_clew_ends_the_listening_a_given_up_call_began_again() {
    let (_turn, mut app, script, _, _) = wake_app("wake-given-up-bye", "", 1);
    app.voice.transcriber = Arc::new(InTurn(Mutex::new(
        [
            "Hey cool, it works now.",
            "Hey, Clew, open settings.",
            "Bye, Clew.",
        ]
        .map(String::from)
        .into(),
    )));
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    let _ = app.update(Message::Voice(VoiceMsg::Tick));
    let _ = app.update(Message::Voice(VoiceMsg::Tick));
    settle(&mut app, task);
    assert!(app.settings.open, "{}", app.status);
    assert!(
        !app.voice.mic_on && app.voice.wake.is_waiting(),
        "{}",
        app.status
    );
}

/// "Bye, Clew" worked out late — its listening turned off, and another
/// begun — lets go of what was said after it in its own all the same.
#[test]
fn a_late_bye_clew_lets_go_of_what_followed_it() {
    let (mut app, script, _) = voice_app("voice-bye-late-rest", "");
    app.voice.transcriber = Arc::new(InTurn(Mutex::new(
        ["Bye, Clew.", "Open settings."].map(String::from).into(),
    )));
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    // Said after it, still being heard as the key turns it off: cut, and
    // waiting to be worked out.
    script.lock().unwrap().silence = Some(0.2);
    app.voice.forget_last_press();
    let off = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(!app.voice.mic_on);
    script.lock().unwrap().silence = None;
    app.voice.forget_last_press();
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(app.voice.mic_on);
    settle(&mut app, task);
    settle(&mut app, off);
    assert!(!app.settings.open, "{}", app.status);
    assert!(
        app.voice.mic_on && app.voice.is_listening(),
        "{}",
        app.status
    );
}

/// "Bye, Clew" worked out once its listening had ended and another begun
/// — the key pressed off and on meanwhile — ends nothing of the new one.
#[test]
fn a_late_bye_clew_ends_nothing_of_a_new_listening() {
    let (mut app, script, _) = voice_app("voice-bye-late", "Bye, Clew.");
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    script.lock().unwrap().silence = None;
    app.voice.forget_last_press();
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(!app.voice.mic_on);
    app.voice.forget_last_press();
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(app.voice.mic_on && app.voice.is_listening());
    settle(&mut app, task);
    assert!(
        app.voice.mic_on && app.voice.is_listening(),
        "{}",
        app.status
    );
}

/// The voice key pressed with nothing being heard, as a call holds an
/// answer on its way to being read: the call ends, and so does the hold.
#[test]
fn the_voice_key_lets_go_of_a_calls_hold() {
    let (_turn, mut app, _script, _, _) = wake_app("wake-key-hold", "", 1);
    app.proj.ask_turns.push(crate::app::model::AskTurn {
        stream: 7,
        question: "what does total do?".into(),
        spoken: true,
        streaming: true,
        ..Default::default()
    });
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    assert!(app.voice.speech.held());
    app.voice.forget_last_press();
    let task = app.update(Message::Voice(VoiceMsg::Toggle));
    settle(&mut app, task);
    assert!(!app.voice.mic_on);
    assert!(!app.voice.speech.held(), "let go of");
}

/// "Hey, Clew, stop listening" said over Clew: the call is proven, but
/// what it says only gets the hint — Clew goes on, and listens on.
#[test]
fn stop_listening_called_over_clew_lets_it_go_on() {
    let (_turn, mut app, script, _, _) =
        wake_app("wake-label-over", "Hey, Clew, stop listening.", 1);
    app.voice.speech.speak_for_test(Box::new(Playing), 0.3);
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    assert!(app.voice.speech.held());
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    settle(&mut app, task);
    assert!(!app.voice.speech.held());
    assert!(app.voice.speech.is_speaking(), "it goes on");
    assert!(app.voice.mic_on);
    assert_eq!(app.status, "Say “Bye, Clew” to stop listening");
}

/// The microphone turned off while what came with a call is still being
/// said: it is cut, and is still the call's — no name in it, none of it is
/// done.
#[test]
fn turned_off_mid_call_its_words_still_prove_it() {
    let (_turn, mut app, script, _, _) =
        wake_app("wake-off-midway", "Hey cool, can you open the settings", 1);
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    script.lock().unwrap().silence = Some(0.2);
    app.voice.forget_last_press();
    let task = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(!app.voice.mic_on);
    settle(&mut app, task);
    assert!(!app.settings.open, "no call: nothing done");
    assert!(app.proj.ask_turns.is_empty() && app.proj.ask_input.is_empty());
    assert_eq!(app.voice.wake.unproven, None);
}

/// Clew's own words, heard back as it speaks them, name it — "say “Hey,
/// Clew”" — but are no call: it goes on, and none of them is done.
#[test]
fn clews_own_words_naming_it_are_no_call() {
    let said = "Say Hey Clew, open settings, and it opens them for you.";
    let (_turn, mut app, script, _, _) = wake_app("wake-own-words", said, 1);
    app.voice.speech.speak_for_test(Box::new(Playing), 0.3);
    app.voice.speech.said_for_test(said);
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    assert!(app.voice.speech.held());
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    settle(&mut app, task);
    assert!(app.voice.speech.is_speaking(), "it goes on");
    assert!(!app.voice.speech.held());
    assert!(!app.settings.open, "none of it done");
}

/// A word that puts away, said over Clew ("Hey, Clew, cancel"), stops it
/// reading — as Esc does first — and nothing more: the agent's card that
/// waits, its own answer called "Cancel", is not answered by it, nor Ask
/// put away.
#[test]
fn a_word_that_closes_said_over_clew_only_stops_it() {
    use crate::app::model::{Approval, ApprovalKey, ApprovalOption};
    let (turn, mut app, script, _, _) = wake_app("wake-cancel-over", "Hey, Clew. Cancel.", 1);
    app.ask_view = AskView::Compact;
    app.proj.ask_turns.push(crate::app::model::AskTurn {
        stream: 5,
        question: "clean up".into(),
        streaming: true,
        ..Default::default()
    });
    app.proj.ask_turns[0].extras.approvals.push(Approval {
        key: ApprovalKey::Mcp { call: 1 },
        mark: None,
        title: "files wants to delete".into(),
        detail: String::new(),
        options: vec![
            ApprovalOption {
                id: "allow".into(),
                label: "Allow".into(),
                allows: true,
                always: false,
            },
            ApprovalOption {
                id: "reject".into(),
                label: "Cancel".into(),
                allows: false,
                always: false,
            },
        ],
    });
    app.voice.speech.speak_for_test(Box::new(Playing), 0.3);
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    for message in run_task(task) {
        let _ = app.update(message);
    }
    assert!(!app.voice.speech.is_speaking(), "Clew not stopped");
    assert_eq!(app.status, "Stopped speaking");
    assert_eq!(
        app.proj.ask_turns[0].extras.approvals.len(),
        1,
        "the agent's tool call declined"
    );
    assert!(app.ask_view.is_open(), "Ask put away");
    drop(app);
    drop(turn);
}

/// Clew's speaker kept open and silent — all of an answer so far said,
/// the rest still coming: Clew still speaks as the window shows it, and
/// Esc would stop it first; so does "Hey, Clew, close", and nothing more.
#[test]
fn a_word_that_closes_said_as_clew_waits_stops_it_as_esc_does() {
    let (turn, mut app, script, _, _) = wake_app("wake-close-quiet", "Hey, Clew. Close.", 1);
    app.voice.speech.speak_for_test(Box::new(Played), 0.0);
    app.voice
        .speech
        .last_heard_for_test(std::time::Duration::from_secs(2));
    assert!(app.voice.speech.is_speaking());
    assert!(!app.voice.speech.heard_within(std::time::Duration::ZERO));
    app.proj.find.open = true;
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    assert!(app.voice.speech.held());
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    settle(&mut app, task);
    assert!(!app.voice.speech.is_speaking(), "Clew not stopped");
    assert!(app.proj.find.open, "{}", app.status);
    assert_eq!(app.status, "Stopped speaking");
    drop(app);
    drop(turn);
}

/// "Hey, Clew" in Clew's own last words — "just say “Hey, Clew, open
/// settings”" — told of by the spotter only once Clew has gone quiet, its
/// speaker still open or closed since, in a piece two seconds long: Clew's
/// voice may be in what the call was heard in, its own words heard back,
/// and no call.
#[test]
fn clews_own_call_told_of_late_is_no_call() {
    let said = "Just say Hey Clew, open settings.";
    for open in [true, false] {
        let (turn, mut app, script, _, _) = wake_app("wake-own-late", said, 1);
        if open {
            app.voice.speech.speak_for_test(Box::new(Played), 0.0);
        }
        app.voice.speech.said_for_test(said);
        app.voice
            .speech
            .last_heard_for_test(std::time::Duration::from_millis(2500));
        assert!(!app.voice.speech.heard_within(std::time::Duration::ZERO));
        assert!(!wait_step(&mut app));
        assert!(wait_step(&mut app));
        // Clew's voice may be in it: what was heard is kept whole, for its
        // words to tell.
        let lead = app.voice.wake.lead.as_ref().expect("what was heard kept");
        assert_eq!(lead.samples.len(), 64_000, "open {open}");
        script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
        let task = app.update(Message::Voice(VoiceMsg::Tick));
        settle(&mut app, task);
        assert!(!app.settings.open, "open {open}: {}", app.status);
        assert_eq!(app.status, "Waiting for “Hey, Clew”", "open {open}");
        assert!(!app.voice.speech.held(), "open {open}: Clew not let go on");
        drop(app);
        drop(turn);
    }
}

/// A call heard as Clew waits, silent, for more of an answer is one: no
/// voice of Clew's was there to be heard as the call.
#[test]
fn a_call_in_clews_silence_is_one() {
    let (turn, mut app, script, _, _) =
        wake_app("wake-quiet-no-talk-over", "Hey, Clew, open settings.", 1);
    script.lock().unwrap().rate = 48_000;
    app.voice.speech.speak_for_test(Box::new(Played), 0.0);
    app.voice
        .speech
        .last_heard_for_test(std::time::Duration::from_secs(3));
    assert!(app.voice.speech.is_speaking());
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    assert!(app.voice.mic_on, "the call let go of: {}", app.status);
    // Clew held by the call: the microphone listens on, not waiting for it.
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    settle(&mut app, task);
    assert!(app.voice.is_listening(), "{}", app.status);
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    settle(&mut app, task);
    assert!(app.settings.open, "{}", app.status);
    assert!(!app.voice.speech.is_speaking(), "Clew not stopped");
    drop(app);
    drop(turn);
}

/// A call made just after Clew is done — its speaker closed — is heard
/// out, not dropped unheard: what is heard with it decides, and words that
/// are not Clew's are a call.
#[test]
fn a_call_just_after_clew_is_heard() {
    let (turn, mut app, script, _, _) =
        wake_app("wake-after-no-talk-over", "Hey, Clew, open settings.", 1);
    app.voice
        .speech
        .said_for_test("The total adds every price, then takes off the discount.");
    app.voice
        .speech
        .last_heard_for_test(std::time::Duration::from_millis(500));
    assert!(!app.voice.speech.is_speaking());
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    assert!(app.voice.mic_on, "the call dropped: {}", app.status);
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    settle(&mut app, task);
    assert!(app.settings.open, "{}", app.status);
    drop(app);
    drop(turn);
}

/// Clew's own last sentence, kept with a call from before it — "Just say
/// “Hey, Clew, open settings”." — is not the reader's: what is heard
/// starts at the sentence that calls Clew. Words of the reader's own, or no
/// later call, keep all of it.
#[test]
fn a_call_starts_past_clews_own_sentence() {
    use crate::app::voice::past_clews_words;
    let taught = vec!["Just say Hey Clew, open settings.".to_string()];
    let twice = "Just say Hey Clew, open settings. Hey, Clew, open settings.";
    assert_eq!(
        past_clews_words(twice, &taught),
        "Hey, Clew, open settings."
    );
    for kept in [
        "Hey, Clew, open settings.",
        "Hey, Clew. What does Clew do?",
        "I like this one. Hey, Clew, open settings.",
        "Just say Hey Clew, open settings. Then it rounds.",
    ] {
        assert_eq!(past_clews_words(kept, &taught), kept);
    }
    assert_eq!(past_clews_words(twice, &[]), twice);
    // The reader's own sentence after a long one of Clew's is judged on
    // its own, and kept.
    let long = vec![
        "The total adds every price, then takes off the discount, so just say Hey Clew, open \
         settings."
            .to_string(),
    ];
    let mixed = format!("{} Okay, let me try. Hey, Clew, open settings.", long[0]);
    assert_eq!(
        past_clews_words(&mixed, &long),
        "Okay, let me try. Hey, Clew, open settings."
    );
    // A dot with no space after it ends no sentence.
    let unspaced = "Clew reads cart.Hey, Clew, open settings.";
    assert_eq!(
        past_clews_words(unspaced, &["Clew reads cart.".to_string()]),
        unspaced
    );
    // One closed by a quote does; and one of Chinese, written unspaced.
    let quoted = vec!["Just say \"Hey Clew, open settings.\"".to_string()];
    assert_eq!(
        past_clews_words(&format!("{} Hey, Clew, open settings.", quoted[0]), &quoted),
        "Hey, Clew, open settings."
    );
    assert_eq!(
        past_clews_words(
            "记住这个。Hey, Clew, open settings.",
            &["记住这个。".to_string()]
        ),
        "Hey, Clew, open settings."
    );
    // "Bye, Clew" after Clew's sentence is the reader's too.
    assert_eq!(
        past_clews_words("Just say Hey Clew, open settings. Bye, Clew.", &taught),
        "Bye, Clew."
    );
}

/// A call is Clew's own voice heard back only if Clew named itself as a
/// call is in what it played as the phrase may have been said — else the
/// phrase the spotter woke on was not Clew's to say — and what was heard
/// is mostly its words. A call said after what was left of Clew's other
/// words is the reader's, bare or not; Clew's own "…Hey, Clew" is Clew's,
/// a word of it misheard or not.
#[test]
fn clews_own_voice_needs_it_to_have_named_itself() {
    use crate::app::voice::calls_in;
    // Clew's sentences, all played as the phrase may have been said.
    let clews_own = |heard: &str, said: &[String]| {
        let named = said.iter().map(|s| calls_in(s)).sum();
        crate::app::voice::clews_own(heard, said, named)
    };
    let total = vec!["The total adds every price, then takes off the discount.".to_string()];
    for heard in [
        "The total adds every price, then takes off the discount. Hey, Clew, open settings.",
        "The total adds every price, then takes off the discount. Hey, Clew.",
    ] {
        assert!(!clews_own(heard, &total), "{heard}");
    }
    let own = vec!["Turn it on in Settings. Hey, Clew starts listening.".to_string()];
    for heard in [
        "Turn it on in Settings. Hey, Clew.",
        "Turn it on in Settings. Hey, Clew, start listing.",
    ] {
        assert!(clews_own(heard, &own), "{heard}");
    }
    // A call more than Clew made is the reader's, said after Clew taught
    // it — even word for word; Clew's own, named twice, heard back is not.
    let taught = vec!["Just say Hey Clew, open settings.".to_string()];
    for heard in [
        "Just say Hey Clew, open settings. Hey, Clew, stop.",
        "Just say Hey Clew, open settings. Hey, Clew, open settings.",
    ] {
        assert!(!clews_own(heard, &taught), "{heard}");
    }
    let twice = vec!["Say Hey Clew. Hey Clew, then, listens.".to_string()];
    assert!(clews_own("Say Hey Clew. Hey Clew, then, listens.", &twice));
    assert!(!clews_own("Hey, Clew, open settings.", &[]));
    // Clew taught the call a while before, and played none since: the
    // reader's call, every word of it Clew's.
    let before = vec![
        "Say Hey Clew, stop, or press Esc.".to_string(),
        "It goes on where it paused.".to_string(),
    ];
    assert!(!crate::app::voice::clews_own(
        "Hey, Clew, stop.",
        &before,
        0
    ));
    assert!(crate::app::voice::clews_own("Hey, Clew, stop.", &before, 1));
}

/// The reader's call said just after Clew taught it, Clew's sentence heard
/// with it, Clew's voice in it: a call more than Clew made — the reader's.
#[test]
fn a_call_just_after_clew_taught_it_is_the_readers() {
    let (turn, mut app, script, _, _) = wake_app(
        "wake-taught-echo",
        "Just say Hey Clew, open settings. Hey, Clew, open settings.",
        1,
    );
    app.voice
        .speech
        .said_for_test("Just say Hey Clew, open settings.");
    app.voice
        .speech
        .last_heard_for_test(std::time::Duration::from_millis(500));
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    settle(&mut app, task);
    assert!(app.settings.open, "{}", app.status);
    drop(app);
    drop(turn);
}

/// "Bye, Clew" after Clew's own sentence, an answer on its way to being
/// read aloud: it ends listening, and lets the answer be read — as "Bye,
/// Clew" does, told past Clew's words.
#[test]
fn bye_clew_after_clews_sentence_lets_an_answer_be_read() {
    let (turn, mut app, script, _, _) = wake_app(
        "wake-bye-after-taught-coming",
        "Just say Hey Clew, open settings. Bye, Clew.",
        1,
    );
    app.voice
        .speech
        .said_for_test("Just say Hey Clew, open settings.");
    app.voice
        .speech
        .last_heard_for_test(std::time::Duration::from_secs(10));
    app.proj.ask_turns.push(crate::app::model::AskTurn {
        stream: 7,
        question: "how do I open settings?".into(),
        spoken: true,
        streaming: true,
        ..Default::default()
    });
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    assert!(app.voice.speech.held(), "the answer coming held");
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    settle(&mut app, task);
    assert!(!app.settings.open, "{}", app.status);
    assert!(app.voice.wake.is_waiting(), "{}", app.status);
    assert!(app.answer_read_aloud_coming(), "the answer stopped");
    drop(app);
    drop(turn);
}

/// A call said over Clew, what was left of Clew's voice heard with it: the
/// reader's call, though most of what was heard is Clew's.
#[test]
fn a_call_over_what_is_left_of_clews_voice_is_the_readers() {
    let (turn, mut app, script, _, _) = wake_app(
        "wake-call-over-leftover",
        "The total adds every price, then takes off the discount. Hey, Clew, open settings.",
        1,
    );
    app.voice.speech.speak_for_test(Box::new(Playing), 0.3);
    app.voice
        .speech
        .said_for_test("The total adds every price, then takes off the discount.");
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    settle(&mut app, task);
    assert!(app.settings.open, "{}", app.status);
    drop(app);
    drop(turn);
}

/// "Bye, Clew" said after Clew's own sentence, kept from before the call
/// that sentence made: listening ends — Clew's "open settings" is not run.
#[test]
fn bye_clew_after_clews_sentence_ends_listening() {
    let (turn, mut app, script, _, _) = wake_app(
        "wake-bye-after-taught",
        "Just say Hey Clew, open settings. Bye, Clew.",
        1,
    );
    app.voice
        .speech
        .said_for_test("Just say Hey Clew, open settings.");
    app.voice
        .speech
        .last_heard_for_test(std::time::Duration::from_secs(10));
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    settle(&mut app, task);
    assert!(!app.settings.open, "{}", app.status);
    assert!(app.voice.wake.is_waiting(), "{}", app.status);
    drop(app);
    drop(turn);
}

/// Clew taught the call at the end of its last answer — "Say “Hey, Clew,
/// stop”, or press Esc." — a minute ago, and has said a second of its next;
/// said over it, the reader's "Hey, Clew, stop" is a call, every word of it
/// Clew's: the phrase was not in what Clew was heard saying as it was said,
/// however little it has said since.
#[test]
fn a_call_clew_taught_before_its_sentence_is_the_readers() {
    let (turn, mut app, script, _, _) = wake_app("wake-taught-before", "Hey, Clew, stop.", 1);
    // Pieces of two thirds of a second to the spotter.
    script.lock().unwrap().rate = 48_000;
    app.voice.speech.speak_for_test(Box::new(Playing), 0.3);
    app.voice
        .speech
        .said_lasting_for_test("Say Hey Clew, stop, or press Esc.", 3.0);
    app.voice
        .speech
        .last_heard_for_test(std::time::Duration::from_secs(60));
    // One second of it played, one still to play.
    app.voice
        .speech
        .said_lasting_for_test("It goes on where it paused.", 2.0);
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    assert!(app.voice.speech.held());
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    settle(&mut app, task);
    assert!(!app.voice.speech.is_speaking(), "{}", app.status);
    assert_eq!(app.status, "Stopped speaking");
    drop(app);
    drop(turn);
}

/// Clew's own "…in Settings. Hey, Clew." heard back, its voice in it: no
/// call, though what follows its last sentence, alone, is too short to be
/// taken for Clew's. Whether it was a call is judged on all that was heard;
/// the status line only says Clew waits again.
#[test]
fn clews_own_call_after_its_sentence_is_no_call() {
    let said = "Turn it on in Settings. Hey, Clew.";
    let (turn, mut app, script, _, _) = wake_app("wake-own-short", said, 1);
    app.voice
        .speech
        .said_for_test("Turn it on in Settings. Hey, Clew starts listening.");
    app.voice
        .speech
        .last_heard_for_test(std::time::Duration::from_millis(500));
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    settle(&mut app, task);
    assert!(app.voice.wake.is_waiting(), "{}", app.status);
    assert_eq!(app.status, "Waiting for “Hey, Clew”");
    drop(app);
    drop(turn);
}

/// A call Clew taught, said just after it — Clew's sentence kept with it,
/// its voice not taken out — runs what the reader said, not what Clew did.
#[test]
fn a_call_with_clews_sentence_before_it_runs_the_readers() {
    let (turn, mut app, script, _, _) = wake_app(
        "wake-taught-heard-back",
        "Just say Hey Clew, open settings. Hey, Clew, open settings.",
        1,
    );
    app.voice
        .speech
        .said_for_test("Just say Hey Clew, open settings.");
    app.voice
        .speech
        .last_heard_for_test(std::time::Duration::from_secs(10));
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    settle(&mut app, task);
    assert!(app.settings.open, "{}", app.status);
    drop(app);
    drop(turn);
}

/// A call Clew taught — "just say “Hey, Clew, open settings”" — said once
/// Clew has been quiet a moment: its voice is not in what the call was
/// heard in, and it is a call, though every word of it is Clew's.
#[test]
fn a_call_clew_taught_is_one_said_after_it() {
    let (turn, mut app, script, _, _) = wake_app("wake-taught", "Hey, Clew, open settings.", 1);
    // Pieces of two thirds of a second to the spotter, not two seconds:
    // what it told of the call in began well after Clew was last heard.
    script.lock().unwrap().rate = 48_000;
    app.voice
        .speech
        .said_for_test("Just say Hey Clew, open settings.");
    app.voice
        .speech
        .last_heard_for_test(std::time::Duration::from_millis(3500));
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    settle(&mut app, task);
    assert!(app.settings.open, "{}", app.status);
    drop(app);
    drop(turn);
}

/// A call said with Clew silent — an answer only coming, Clew not heard
/// for a while — is not taken for Clew's own words heard back, though it
/// repeats what Clew said last ("say “Hey, Clew, open settings”"): there
/// was no voice to hear back.
#[test]
fn a_call_with_clew_silent_is_no_echo() {
    let (turn, mut app, script, _, _) =
        wake_app("wake-coming-echo", "Hey, Clew, open settings.", 1);
    app.voice
        .speech
        .said_for_test("Say Hey Clew, open settings.");
    app.proj.ask_turns.push(crate::app::model::AskTurn {
        stream: 7,
        question: "how do I change the voice?".into(),
        spoken: true,
        streaming: true,
        ..Default::default()
    });
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    assert!(app.voice.speech.held(), "the answer coming held");
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    settle(&mut app, task);
    assert!(app.settings.open, "{}", app.status);
    drop(app);
    drop(turn);
}

/// "Hey, Clew, close" said as an answer is only coming to be read aloud —
/// nothing of it heard yet — is not said over Clew: it closes what is on
/// top, as with Clew quiet, and says nothing of stopping Clew.
#[test]
fn a_word_that_closes_said_as_an_answer_comes_closes() {
    let (turn, mut app, script, _, _) = wake_app("wake-close-coming", "Hey, Clew. Close.", 1);
    app.proj.ask_turns.push(crate::app::model::AskTurn {
        stream: 7,
        question: "what does total do?".into(),
        spoken: true,
        streaming: true,
        ..Default::default()
    });
    app.proj.find.open = true;
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    assert!(app.voice.speech.held(), "the answer coming held");
    assert!(!app.voice.speech.is_speaking());
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    for message in run_task(task) {
        let _ = app.update(message);
    }
    assert!(!app.proj.find.open, "{}", app.status);
    assert_ne!(app.status, "Stopped speaking");
    drop(app);
    drop(turn);
}

/// "Bye, Clew" said over Clew is said to it, but ends listening, not what
/// Clew says: it goes on reading, the microphone waiting for its name
/// again.
#[test]
fn bye_clew_over_clew_lets_it_go_on() {
    for said in ["Bye, Clew.", "Hey, Clew. Bye, Clew."] {
        bye_over_clew(said);
    }
}

fn bye_over_clew(said: &str) {
    let (turn, mut app, script, _, _) = wake_app("wake-bye-over", said, 1);
    app.voice.speech.speak_for_test(Box::new(Playing), 0.3);
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    assert!(app.voice.speech.held());
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    for message in run_task(task) {
        let _ = app.update(message);
    }
    assert!(!app.voice.speech.held(), "{said}");
    assert!(app.voice.speech.is_speaking(), "{said}: goes on reading");
    assert!(!app.voice.mic_on && app.voice.wake.is_waiting(), "{said}");
    assert_eq!(
        app.voice.heard.as_ref().map(|h| &h.outcome),
        Some(&HeardOutcome::Ran("Stop Listening".into()))
    );
    drop(app);
    drop(turn);
}

/// Held for a call longer than it takes to hear — Clew went on — the call
/// proven still stops it; stopped and held again since, by words said over
/// it, what was no call does not let it go on: those words decide.
#[test]
fn a_call_ends_only_its_own_hold() {
    let (turn, mut app, script, _, _) = wake_app("wake-held-long", "Hey, Clew, open settings.", 1);
    app.voice.speech.speak_for_test(Box::new(Playing), 0.3);
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    // What was said with the call ends, and is worked out meanwhile.
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    app.voice
        .speech
        .hold_since_for_test(std::time::Duration::from_secs(13));
    let _ = app.update(Message::Voice(VoiceMsg::SpeakTick));
    assert!(!app.voice.speech.held() && app.voice.speech.is_speaking());
    settle(&mut app, task);
    assert!(!app.voice.speech.is_speaking(), "stopped for the call");
    drop(app);
    drop(turn);
    let (turn, mut app, script, _, _) = wake_app("wake-held-again", "Hey cool, it works now.", 1);
    app.voice.speech.speak_for_test(Box::new(Playing), 0.3);
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    app.stop_speaking();
    // Clew speaks again, and words said over it hold it: no call either,
    // they let it go on.
    app.voice.speech.speak_for_test(Box::new(Playing), 0.3);
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    assert!(app.voice.speech.held(), "held for the words said over it");
    settle(&mut app, task);
    assert!(!app.voice.speech.held() && app.voice.speech.is_speaking());
    drop(app);
    drop(turn);
    // Gone on, held too long, then held again by words said over it, still
    // being said: what was heard with the call, nothing written down, does
    // not let it go on — those words, not yet heard out, decide.
    let (turn, mut app, script, _, _) = wake_app("wake-held-twice", "", 1);
    app.voice.speech.speak_for_test(Box::new(Playing), 0.3);
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    app.voice
        .speech
        .hold_since_for_test(std::time::Duration::from_secs(13));
    let _ = app.update(Message::Voice(VoiceMsg::SpeakTick));
    assert!(!app.voice.speech.held());
    script.lock().unwrap().silence = Some(0.1);
    let _ = app.update(Message::Voice(VoiceMsg::Tick));
    assert!(app.voice.speech.held(), "held by the words said over it");
    settle(&mut app, task);
    assert!(app.voice.speech.held(), "still, for those words");
    drop(app);
    drop(turn);
    // The same, what was heard with the call no call: listening ends, the
    // words said over Clew let go of unheard — and Clew goes on.
    let (turn, mut app, script, _, _) = wake_app("wake-held-dropped", "Hey cool, it works now.", 1);
    app.voice.speech.speak_for_test(Box::new(Playing), 0.3);
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    app.voice
        .speech
        .hold_since_for_test(std::time::Duration::from_secs(13));
    let _ = app.update(Message::Voice(VoiceMsg::SpeakTick));
    script.lock().unwrap().silence = Some(0.1);
    let _ = app.update(Message::Voice(VoiceMsg::Tick));
    assert!(app.voice.speech.held());
    settle(&mut app, task);
    assert!(!app.voice.mic_on, "no call");
    assert!(!app.voice.speech.held() && app.voice.speech.is_speaking());
    drop(app);
    drop(turn);
}

/// Words said over Clew in a listening ended since — a call given up on —
/// still to be worked out, and a call heard after them: both hold Clew by
/// the one hold. `words` are what is worked out, in turn: what was heard
/// with someone's "Hey cool", then — `bye_first` — what was said before
/// Clew began reading, then what was said over it. Returned: the window,
/// listening for the second call, and the task working out what was said
/// after the first.
fn held_by_words_then_called(tag: &str, words: &[&str], bye_first: bool) -> SharedHold {
    let (turn, mut app, script, _, spots) = wake_app(tag, "", 1);
    app.voice.transcriber = Arc::new(InTurn(Mutex::new(
        words.iter().map(|w| w.to_string()).collect(),
    )));
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    // Someone's "Hey cool": listening, Clew quiet — then, maybe, "Bye,
    // Clew".
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let first = app.update(Message::Voice(VoiceMsg::Tick));
    if bye_first {
        let _ = app.update(Message::Voice(VoiceMsg::Tick));
    }
    // Clew reads, and is talked over: held, the words waiting.
    app.voice.speech.speak_for_test(Box::new(Playing), 0.3);
    let _ = app.update(Message::Voice(VoiceMsg::Tick));
    assert!(app.voice.speech.held(), "held for the words said over it");
    script.lock().unwrap().silence = None;
    // The first call worked out: none — listening ends, the words still
    // waiting, Clew still held for them.
    let mut rest = Vec::new();
    for message in run_task(first) {
        rest.push(app.update(message));
    }
    assert!(
        !app.voice.mic_on && app.voice.wake.is_waiting(),
        "{}",
        app.status
    );
    assert!(app.voice.speech.held(), "still held for the words");
    // "Hey, Clew", said for real.
    let heard = spots.pieces.lock().unwrap().len();
    *spots.call.lock().unwrap() = heard + 1;
    for _ in 0..3 {
        if app.voice.mic_on {
            break;
        }
        wait_step(&mut app);
    }
    assert!(app.voice.mic_on, "{}", app.status);
    assert!(app.voice.speech.held(), "held for the call too");
    (turn, app, script, Task::batch(rest))
}

type SharedHold = (
    std::sync::MutexGuard<'static, ()>,
    App,
    Arc<Mutex<MicScript>>,
    Task<Message>,
);

/// A late "Bye, Clew" lets go of the words said over Clew after it — but
/// not of Clew, held by the same hold for a call heard since: the call's
/// words decide, and stop it.
#[test]
fn a_late_bye_clew_leaves_clew_held_for_a_call_since() {
    let (turn, mut app, script, rest) = held_by_words_then_called(
        "wake-shared-bye",
        // What was said over Clew is let go of before it is worked out.
        &[
            "Hey cool, it works now.",
            "Bye, Clew.",
            "Hey, Clew, open settings.",
        ],
        true,
    );
    // The goodbye, worked out: what followed it in its listening let go.
    for message in run_task(rest) {
        let _ = app.update(message);
    }
    assert!(app.voice.mic_on, "the call's listening goes on");
    assert!(app.voice.speech.held(), "held for the call still");
    // The call's own words: it was one.
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    script.lock().unwrap().silence = None;
    settle(&mut app, task);
    assert!(app.settings.open, "{}", app.status);
    assert!(!app.voice.speech.is_speaking(), "stopped for the call");
    drop(app);
    drop(turn);
}

/// A call heard after words said over Clew, let go of unheard — the
/// microphone failing — leaves Clew held for those words, still to be
/// worked out: said to Clew, they stop it.
#[test]
fn a_call_let_go_of_leaves_clew_held_for_words_before_it() {
    let (turn, mut app, script, rest) = held_by_words_then_called(
        "wake-shared-unheard",
        &["Hey cool, it works now.", "Hey, Clew, open settings."],
        false,
    );
    script.lock().unwrap().error = Some("unplugged".into());
    let _ = app.update(Message::Voice(VoiceMsg::Tick));
    assert!(!app.voice.mic_on, "{}", app.status);
    assert!(app.voice.speech.held(), "held for the words still");
    script.lock().unwrap().error = None;
    settle(&mut app, rest);
    assert!(app.settings.open, "{}", app.status);
    assert!(!app.voice.speech.is_speaking(), "stopped by the words");
    drop(app);
    drop(turn);
}

/// Words said over Clew after a "Bye, Clew", and a call heard since, let
/// go of unheard — the microphone failing: Clew, held for those words
/// still, goes on once the late goodbye lets go of them.
#[test]
fn a_late_bye_clew_lets_clew_go_on_once_nothing_holds_it() {
    let (turn, mut app, script, rest) = held_by_words_then_called(
        "wake-shared-bye-unheard",
        &["Hey cool, it works now.", "Bye, Clew."],
        true,
    );
    script.lock().unwrap().error = Some("unplugged".into());
    let _ = app.update(Message::Voice(VoiceMsg::Tick));
    assert!(app.voice.speech.held(), "held for the words still");
    script.lock().unwrap().error = None;
    settle(&mut app, rest);
    assert!(!app.voice.speech.held(), "nothing holds it");
    assert!(app.voice.speech.is_speaking(), "goes on");
    drop(app);
    drop(turn);
}

/// Called by its name over Clew — Settings' Try, an answer waiting for it
/// to end — the reader takes the floor, as with the voice key: Clew stops,
/// and the answer waits no more.
#[test]
fn a_call_over_clew_lets_go_of_what_waits_to_be_said() {
    let (turn, mut app, script, _, _) =
        wake_app("wake-call-put-off", "Hey, Clew, open settings.", 1);
    app.ask_view = AskView::Compact;
    app.proj.ask_turns.push(crate::app::model::AskTurn {
        stream: 7,
        question: "what does total do?".into(),
        spoken: true,
        ..Default::default()
    });
    app.voice.speech.speak_for_test(Box::new(Playing), 0.3);
    app.voice.speech.put_off_for_test(7);
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    script.lock().unwrap().silence = None;
    assert!(app.voice.speech.has_put_off(), "waits while Try is said");
    settle(&mut app, task);
    assert!(app.settings.open, "{}", app.status);
    assert!(!app.voice.speech.is_speaking(), "stopped for the call");
    assert!(!app.voice.speech.has_put_off(), "the reader has the floor");
    drop(app);
    drop(turn);
}

/// The microphone turned off while what was said after a call is worked
/// out: a call named in it after all runs what was asked, but listening
/// does not begin again — it was turned off.
#[test]
fn a_call_named_late_leaves_the_microphone_off() {
    let (_turn, mut app, script, _, _) = wake_app("wake-late-off", "", 1);
    app.voice.transcriber = Arc::new(InTurn(Mutex::new(
        ["Hey cool, it works now.", "Hey, Clew, open settings."]
            .map(String::from)
            .into(),
    )));
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    let _ = app.update(Message::Voice(VoiceMsg::Tick));
    script.lock().unwrap().silence = None;
    app.voice.forget_last_press();
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(!app.voice.mic_on);
    assert_eq!(app.voice.wake.unproven, None, "listening ended");
    settle(&mut app, task);
    assert!(app.settings.open, "{}", app.status);
    assert!(!app.voice.mic_on, "turned off, it stays off");
}

/// The voice key pressed as a call that held Clew is heard out: Clew
/// stops, and the listening is the reader's — the call's words, found to
/// be no call, end nothing of it, and what is said next is said to Clew.
#[test]
fn the_voice_key_takes_a_call_over() {
    let (_turn, mut app, script, _, _) = wake_app("wake-key-over", "", 1);
    app.voice.transcriber = Arc::new(InTurn(Mutex::new(
        ["Hey cool, it works now.", "Open settings."]
            .map(String::from)
            .into(),
    )));
    app.voice.speech.speak_for_test(Box::new(Playing), 0.3);
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    assert!(app.voice.speech.held());
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    script.lock().unwrap().silence = None;
    app.voice.forget_last_press();
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(!app.voice.speech.is_speaking());
    assert!(
        app.voice.wake.held.is_none(),
        "Clew stopped: no call holds it"
    );
    assert!(
        !app.voice.wake.called,
        "the reader's: no going back to wait"
    );
    settle(&mut app, task);
    assert!(
        app.voice.mic_on && app.voice.is_listening(),
        "{}",
        app.status
    );
    assert!(!app.status.starts_with("Didn't hear"), "{}", app.status);
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    settle(&mut app, task);
    assert_eq!(
        app.voice
            .heard
            .as_ref()
            .map(|h| (h.text.as_str(), &h.outcome)),
        Some(("Open settings.", &HeardOutcome::Ran("Settings".into())))
    );
}

/// The voice key pressed while someone is still being heard, a call that
/// held Clew not yet heard out: what they are saying is the call's — no
/// call, it is not asked — and what follows is said to Clew.
#[test]
fn the_voice_key_checks_what_is_being_said_as_the_calls() {
    let (_turn, mut app, script, _, _) = wake_app("wake-key-midway", "", 1);
    app.voice.transcriber = Arc::new(InTurn(Mutex::new(
        ["Hey cool, so the build passes.", "Open settings."]
            .map(String::from)
            .into(),
    )));
    app.voice.speech.speak_for_test(Box::new(Playing), 0.3);
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    script.lock().unwrap().silence = Some(0.2);
    app.voice.forget_last_press();
    let task = app.update(Message::Voice(VoiceMsg::Toggle));
    settle(&mut app, task);
    assert!(app.voice.mic_on && app.voice.is_listening());
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    settle(&mut app, task);
    assert!(app.proj.ask_turns.is_empty() && app.proj.ask_input.is_empty());
    assert_eq!(
        app.voice
            .heard
            .as_ref()
            .map(|h| (h.text.as_str(), &h.outcome)),
        Some(("Open settings.", &HeardOutcome::Ran("Settings".into())))
    );
}

/// "Goodbye, Clew" said once called, the call before it: it waits again —
/// not asked as a question.
#[test]
fn stop_listening_said_with_the_name_stops() {
    let (_turn, mut app, script, _, _) = wake_app("wake-called-stop", "Hey Clew, goodbye Clew.", 1);
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    script.lock().unwrap().silence = None;
    for message in run_task(task) {
        let _ = app.update(message);
    }
    assert!(!app.voice.mic_on && app.voice.wake.is_waiting());
    assert!(app.proj.ask_input.is_empty(), "nothing asked");
}

/// Called, what was heard just before the name is not what was asked —
/// only what was said after it.
#[test]
fn what_was_said_before_the_call_is_not_asked() {
    let (_turn, mut app, script, _, _) = wake_app(
        "wake-said-before",
        "So anyway, hey Clew, open the call graph.",
        1,
    );
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    script.lock().unwrap().silence = None;
    for message in run_task(task) {
        let _ = app.update(message);
    }
    assert_eq!(app.proj.overlay, Some(Overlay::ProjectCalls));
    assert_eq!(
        app.voice.heard.as_ref().map(|h| h.text.as_str()),
        Some("open the call graph.")
    );
}

/// Called while an answer to be read aloud is still on its way: it is held
/// while the call is heard, the microphone listening — not left waiting
/// for it. The call proven, the answer is not read; no call, it is.
#[test]
fn a_call_holds_an_answer_on_its_way_to_being_read() {
    for (words, call) in [
        ("Hey, Clew, open settings.", true),
        ("Hey, cool, it works now.", false),
    ] {
        let (turn, mut app, script, _, _) = wake_app("wake-answer-coming", words, 1);
        app.proj.ask_turns.push(crate::app::model::AskTurn {
            stream: 7,
            question: "what does total do?".into(),
            spoken: true,
            streaming: true,
            ..Default::default()
        });
        assert!(app.answer_read_aloud_coming());
        assert!(!wait_step(&mut app));
        assert!(wait_step(&mut app));
        assert!(app.voice.speech.held());
        let _ = app.update(Message::Voice(VoiceMsg::Tick));
        assert!(app.voice.is_listening(), "not left waiting for it");
        script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
        let task = app.update(Message::Voice(VoiceMsg::Tick));
        for message in run_task(task) {
            let _ = app.update(message);
        }
        assert!(!app.voice.speech.held(), "{words}");
        assert_eq!(app.answer_read_aloud_coming(), !call, "{words}");
        assert_eq!(app.settings.open, call, "{words}");
        drop(app);
        drop(turn);
    }
    // Nothing said after it: what was heard as it was called is worked out
    // on its own, the microphone listening on meanwhile.
    let (_turn, mut app, script, hears, _) = wake_app("wake-answer-quiet", "Hey, cool!", 1);
    app.proj.ask_turns.push(crate::app::model::AskTurn {
        stream: 7,
        question: "what does total do?".into(),
        spoken: true,
        streaming: true,
        ..Default::default()
    });
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    if let VoicePhase::Listening { since, .. } = &mut app.voice.phase {
        *since -= std::time::Duration::from_secs_f32(crate::app::wake::CALL_QUIET + 0.1);
    }
    let taken = script.lock().unwrap().taken;
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    assert!(
        app.voice.is_listening(),
        "listening on meanwhile, Clew held"
    );
    assert_eq!(
        script.lock().unwrap().taken,
        taken,
        "what the microphone hears is left as it is"
    );
    settle(&mut app, task);
    assert_eq!(hears.hints.lock().unwrap().len(), 1, "worked out");
    assert!(!app.voice.speech.held() && app.answer_read_aloud_coming());
    assert!(app.voice.wake.is_waiting(), "{}", app.status);
}

/// What was heard at another rate before the one the microphone hears at
/// now is let go of: the moment before the phrase is of one rate.
#[test]
fn what_was_heard_at_another_rate_is_let_go() {
    let (_turn, mut app, script, hears, _) = wake_app("wake-rate", "open settings", 3);
    assert!(!wait_step(&mut app));
    assert!(!wait_step(&mut app));
    script.lock().unwrap().rate = 48_000;
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    let lead = app.voice.wake.lead.clone().unwrap();
    assert_eq!(lead.rate, 48_000);
    assert_eq!(lead.samples.len(), 2 * spoken().len());
    // Not of the rate of what is said next: not before it either.
    script.lock().unwrap().rate = 16_000;
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    for message in run_task(task) {
        let _ = app.update(message);
    }
    let alone = clew_voice::audio::prepare(&spoken(), 16_000).unwrap().len();
    assert_eq!(*hears.heard_audio.lock().unwrap(), alone);
}

/// A microphone that will not open to wait: waiting stops, saying why —
/// Settings has its Try again — and is not tried again by itself; nor is
/// it taken for a download's failure.
#[test]
fn a_microphone_that_will_not_open_stops_waiting() {
    let _turn = wake_turn();
    let (mut app, _, _) = voice_app("wake-no-mic", "open settings");
    install_wake(app.voice.store.as_ref().unwrap());
    app.voice.wake.spotters = Some(Arc::new(Spots::default()));
    MIC.with(|m| *m.borrow_mut() = None);
    let _ = app.update(Message::Voice(VoiceMsg::SetWake(true)));
    assert!(!app.voice.wake.is_waiting());
    assert_eq!(
        app.voice.wake.failed.as_deref(),
        Some("no microphone is available")
    );
    assert_eq!(app.voice.wake.error, None);
    assert_eq!(
        app.status,
        "Stopped waiting for “Hey, Clew”: no microphone is available"
    );
    assert!(!app.resume_waiting(), "not tried again by itself");
}

/// Waiting needs the keyword spotter, a model to hear what is said with,
/// and to be turned on; and is turned off with the microphone closed and
/// the spotter let go of. Without what hears the call, turning it on
/// fetches it.
#[test]
fn waiting_needs_its_model_and_is_turned_off() {
    let _turn = wake_turn();
    let (mut app, script, _) = voice_app("wake-needs", "open settings");
    let spots = Arc::new(Spots {
        call: Mutex::new(2),
        ..Spots::default()
    });
    app.voice.wake.spotters = Some(spots.clone());
    assert!(!app.resume_waiting(), "not turned on");
    app.voice.wake.error = Some("long ago".into());
    let _ = app.update(Message::Voice(VoiceMsg::SetWake(true)));
    assert_eq!(app.voice.wake.error, None, "turned on again, tried again");
    assert!(VoicePrefs::load().wake, "kept");
    assert!(!app.voice.wake.is_waiting());
    assert!(app.voice.wake.download.is_some(), "fetched with the switch");
    assert!(
        app.status.contains("Downloading Keyword Spotter (33 MB)"),
        "{}",
        app.status
    );
    // It lands, and waiting begins.
    install_wake(app.voice.store.as_ref().unwrap());
    let _ = app.update(Message::Voice(VoiceMsg::WakeDownloaded(Ok(()))));
    assert!(app.voice.wake.is_waiting(), "{}", app.status);
    app.stop_waiting();
    let model = app.voice.prefs.model();
    let whisper = app.voice.store.as_ref().unwrap().path(model);
    std::fs::remove_file(&whisper).unwrap();
    assert!(!app.resume_waiting(), "nothing to hear what is said with");
    std::fs::write(&whisper, b"a model").unwrap();
    app.voice.wake.spotters = None;
    assert!(!app.resume_waiting(), "nothing to hear the phrase with");
    app.voice.wake.spotters = Some(spots.clone());
    assert!(app.resume_waiting());
    // Called with the model to hear with removed meanwhile: nothing to
    // listen with.
    std::fs::remove_file(&whisper).unwrap();
    assert!(!wait_step(&mut app), "loading");
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    assert!(!app.voice.mic_on && !app.voice.wake.is_waiting());
    assert!(app.status.contains("Download"), "{}", app.status);
    std::fs::write(&whisper, b"a model").unwrap();
    assert!(app.resume_waiting());
    let _ = app.update(Message::Voice(VoiceMsg::SetWake(false)));
    assert!(!app.voice.wake.is_waiting());
    assert!(script.lock().unwrap().stopped);
    assert_eq!(*spots.stops.lock().unwrap(), 1);
    assert!(!app.voice.prefs.wake);
    assert!(!VoicePrefs::load().wake, "kept");
}

/// One window waits at a time: another waits once it no longer does.
#[test]
fn one_window_waits_at_a_time() {
    let (_turn, mut first, _, _, spots) = wake_app("wake-first", "open settings", 0);
    let (mut second, _, _) = voice_app("wake-second", "open settings");
    install_wake(second.voice.store.as_ref().unwrap());
    second.voice.wake.spotters = Some(spots.clone());
    second.voice.prefs.wake = true;
    assert!(!second.resume_waiting());
    let _ = first.update(Message::Voice(VoiceMsg::SetWake(false)));
    assert!(second.resume_waiting());
    drop(second);
    assert!(
        first
            .update(Message::Voice(VoiceMsg::SetWake(true)))
            .units()
            == 0
    );
    assert!(first.voice.wake.is_waiting(), "let go of with its window");
}

/// A phrase the spotter hears but listening would not — said softer than
/// listening hears speech, the spotter bringing it up — does not start
/// listening: what was said next would not be heard either. Waiting goes
/// on, afresh; said as loud as listening hears, it is called — told of
/// late, too.
#[test]
fn a_call_too_soft_to_listen_to_is_no_call() {
    let (_turn, mut app, script, _, spots) = wake_app("wake-soft", "open settings", 2);
    script.lock().unwrap().soft = true;
    assert!(!wait_step(&mut app), "loading");
    assert!(!wait_step(&mut app), "the first piece is not the phrase");
    let resets = *spots.resets.lock().unwrap();
    assert!(!wait_step(&mut app), "the second is, too soft to listen to");
    assert!(app.voice.wake.is_waiting());
    assert!(!app.voice.mic_on);
    assert!(!wait_step(&mut app));
    assert_eq!(*spots.resets.lock().unwrap(), resets + 1, "afresh");
    // Said as loud as listening hears, and told of a step late — the
    // spotter behind, what came after the phrase soft — it is called: the
    // phrase is among what was heard last, two seconds back.
    script.lock().unwrap().soft = false;
    *spots.call.lock().unwrap() = spots.pieces.lock().unwrap().len() + 2;
    assert!(!wait_step(&mut app), "heard, not yet told");
    script.lock().unwrap().soft = true;
    assert!(wait_step(&mut app));
    assert!(app.voice.mic_on && app.voice.is_listening());
    // What is kept to be worked out with what is said next reaches as far
    // back as the phrase is looked for, no further.
    let lead = app.voice.wake.lead.as_ref().expect("the lead");
    assert_eq!(
        lead.samples.len(),
        (16_000.0 * crate::app::wake::HEARD_SECONDS) as usize
    );
    // The phrase among it, said aloud two seconds before, however late the
    // spotter told of it: the name in it proves the call.
    let loudest = lead.samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    assert!(loudest > 0.05, "{loudest}");
}

/// A waiting that fails — the microphone, or the spotter not loading —
/// ends, saying why; what an earlier waiting says is nobody's.
#[test]
fn a_waiting_that_fails_says_why() {
    let (_turn, mut app, script, _, spots) = wake_app("wake-fails", "open settings", 0);
    let id = app.voice.wake.wait().unwrap().id;
    let _ = app.update(Message::Voice(VoiceMsg::WaitFailed {
        wait: id - 1,
        error: "long ago".into(),
    }));
    assert!(app.voice.wake.is_waiting());
    *spots.fail.lock().unwrap() = Some("the model could not be loaded".into());
    assert!(wait_step(&mut app));
    assert!(!app.voice.wake.is_waiting());
    assert_eq!(
        app.voice.wake.failed.as_deref(),
        Some("the model could not be loaded")
    );
    assert_eq!(app.voice.wake.error, None, "no download's or removal's");
    assert!(
        app.status.contains("the model could not be loaded"),
        "{}",
        app.status
    );
    assert!(script.lock().unwrap().stopped);
    // What failed would fail again: not tried by itself — only once turned
    // on again.
    assert!(!app.resume_waiting());
    let _ = app.update(Message::Voice(VoiceMsg::SetWake(true)));
    assert!(app.voice.wake.is_waiting());
    assert!(app.voice.wake.failed.is_none());
    assert!(!wait_step(&mut app), "loaded this time");
    // The spotter failing — fallen behind while the computer was busy — is
    // a moment's trouble: it is started again, and waiting goes on.
    *spots.broken.lock().unwrap() = Some("the keyword spotter could not keep up".into());
    let warmed = *spots.warmed.lock().unwrap();
    assert!(!wait_step(&mut app));
    assert!(app.voice.wake.is_waiting());
    assert!(!wait_step(&mut app), "started again");
    assert_eq!(*spots.warmed.lock().unwrap(), warmed + 1);
    assert!(!wait_step(&mut app), "heard again");
    // A failure a while ago is forgotten …
    let wait = app.voice.wake.wait().cloned().unwrap();
    wait.age_failures(crate::app::wake::FAILING_WITHIN);
    // … but failing again and again ends the waiting, saying why — though
    // started again each time, it heard its first pieces between.
    for _ in 1..crate::app::wake::FAILURES {
        *spots.broken.lock().unwrap() = Some("the keyword spotter ended".into());
        assert!(!wait_step(&mut app));
        assert!(app.voice.wake.is_waiting());
        assert!(!wait_step(&mut app), "started again");
        assert!(!wait_step(&mut app), "heard again");
    }
    *spots.broken.lock().unwrap() = Some("the keyword spotter ended".into());
    assert!(wait_step(&mut app));
    assert!(!app.voice.wake.is_waiting());
    assert_eq!(
        app.voice.wake.failed.as_deref(),
        Some("the keyword spotter ended")
    );
    let _ = app.update(Message::Voice(VoiceMsg::SetWake(true)));
    assert!(app.voice.wake.is_waiting());
    // The model removed — in another window — as it waited: not loaded
    // again, and said so.
    crate::app::wake::Waking::stop(&*spots);
    let store = app.voice.store.clone().unwrap();
    let file = clew_voice::wake::dir(&store).join(clew_voice::wake::MODEL.files[0].name);
    std::fs::remove_file(&file).unwrap();
    let warmed = *spots.warmed.lock().unwrap();
    assert!(wait_step(&mut app));
    assert_eq!(*spots.warmed.lock().unwrap(), warmed, "not loaded again");
    assert!(!app.voice.wake.is_waiting());
    assert!(app.status.contains("removed"), "{}", app.status);
    install_wake(&store);
    let _ = app.update(Message::Voice(VoiceMsg::SetWake(true)));
    assert!(app.voice.wake.is_waiting());
    // The microphone lost — unplugged, the system's changed to another: it
    // waits on, on one opened anew. ("Hey, Clew" was over until turned on
    // again in Settings, headphones taken off.)
    let opened = script.lock().unwrap().opened;
    script.lock().unwrap().error = Some("the microphone was unplugged".into());
    assert!(wait_step(&mut app));
    assert!(app.voice.wake.is_waiting(), "{}", app.status);
    assert!(app.voice.wake.failed.is_none());
    assert_eq!(script.lock().unwrap().opened, opened + 1, "opened anew");
    // Lost again at once, there is none to wait on: it ends, saying why.
    assert!(wait_step(&mut app));
    assert!(!app.voice.wake.is_waiting());
    assert!(app.status.contains("unplugged"), "{}", app.status);
    assert!(app.voice.wake.failed.is_some());
}

/// A download of the keyword spotter that is not it.
fn junk_wake_fetch(
    _url: &str,
    max_bytes: u64,
    _cancel: &AtomicBool,
    sink: &mut dyn std::io::Write,
    progress: &mut dyn FnMut(u64, Option<u64>),
) -> Result<u64, String> {
    assert_eq!(max_bytes, clew_voice::wake::MODEL.bytes, "its own cap");
    sink.write_all(b"not the model")
        .map_err(|e| e.to_string())?;
    progress(13, Some(13));
    Ok(13)
}

/// "Hey, Clew" turned on with what hears it missing: it is fetched, the
/// switch the go-ahead. With no speech model to hear what is said after
/// the call, it cannot wait once it is here either, and the status line
/// says what it still needs.
#[test]
fn a_spotter_fetched_without_a_speech_model_says_what_is_missing() {
    let _turn = wake_turn();
    let (mut app, _script, _) = voice_app("wake-download-no-model", "open settings");
    let store = app.voice.store.clone().unwrap();
    std::fs::remove_file(store.path(app.voice.prefs.model())).unwrap();
    app.voice.wake.spotters = Some(Arc::new(Spots::default()));
    let _ = app.update(Message::Voice(VoiceMsg::SetWake(true)));
    assert!(!app.voice.wake.is_waiting());
    assert!(app.voice.wake.download.is_some(), "on its way");
    install_wake(&store);
    let _ = app.update(Message::Voice(VoiceMsg::WakeDownloaded(Ok(()))));
    assert!(!app.voice.wake.is_waiting());
    assert!(
        app.status
            .starts_with("Voice needs a speech model on this computer"),
        "{}",
        app.status
    );
}

/// The microphone lost while it listens — a headset unplugged — listening
/// stops, saying why, and "Hey, Clew" is waited for again on one opened
/// anew.
#[test]
fn a_microphone_lost_while_listening_waits_for_the_call_again() {
    let (_turn, mut app, script, _, _) = wake_app("wake-mic-lost", "open settings", 0);
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(app.voice.is_listening(), "{}", app.status);
    assert!(!app.voice.wake.is_waiting());
    let opened = script.lock().unwrap().opened;
    script.lock().unwrap().error = Some("the device was unplugged".into());
    let _ = app.update(Message::Voice(VoiceMsg::Tick));
    script.lock().unwrap().error = None;
    assert!(!app.voice.mic_on);
    assert!(!app.voice.is_listening());
    assert_eq!(
        app.status,
        "Stopped listening (the device was unplugged). Say “Hey, Clew” to start again"
    );
    assert!(app.voice.wake.is_waiting());
    assert_eq!(script.lock().unwrap().opened, opened + 1, "opened anew");
}

/// The microphone lost while it listens, waiting having failed before —
/// not tried again until the reader turns it on again: the status line
/// says that listening stopped, not that it still listens.
#[test]
fn a_microphone_lost_after_waiting_failed_says_listening_stopped() {
    let (_turn, mut app, script, _, _) = wake_app("wake-mic-lost-failed", "open settings", 0);
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(app.voice.is_listening(), "{}", app.status);
    app.voice.wake.failed = Some("the microphone could not be opened".into());
    script.lock().unwrap().error = Some("the device was unplugged".into());
    let _ = app.update(Message::Voice(VoiceMsg::Tick));
    script.lock().unwrap().error = None;
    assert!(!app.voice.is_listening());
    assert!(!app.voice.wake.is_waiting());
    assert_eq!(app.status, "Stopped listening: the device was unplugged");
}

/// What hears "Hey, Clew" comes with its switch. Turned on where it is
/// missing, it is fetched, checked as it lands; one that did not come says
/// why, and is fetched again once the switch is turned on again; turned
/// off, a fetch under way stops; and once it is here, waiting begins at
/// once — and nothing is fetched for a switch turned on after that. With
/// nothing beside Clew to run it, nothing is fetched at all.
#[test]
fn the_keyword_spotter_comes_with_its_switch() {
    let _turn = wake_turn();
    let (mut app, _script, _) = voice_app("wake-download", "open settings");
    let store = app.voice.store.clone().unwrap();
    // Nothing to run it: the switch fetches nothing.
    app.voice.wake.spotters = None;
    let _ = app.update(Message::Voice(VoiceMsg::SetWake(true)));
    assert!(app.voice.wake.download.is_none());
    let _ = app.update(Message::Voice(VoiceMsg::SetWake(false)));
    app.voice.wake.spotters = Some(Arc::new(Spots::default()));
    app.voice.fetch = junk_wake_fetch;
    let task = app.update(Message::Voice(VoiceMsg::SetWake(true)));
    assert!(app.voice.wake.download.is_some());
    assert!(
        app.status.contains("Downloading Keyword Spotter (33 MB)"),
        "{}",
        app.status
    );
    for message in run_task(task) {
        let _ = app.update(message);
    }
    assert!(app.voice.wake.download.is_none());
    let error = app.voice.wake.error.clone().unwrap();
    assert!(
        error.contains("does not match the published sherpa-onnx-kws-zipformer-zh-en-3M"),
        "{error}"
    );
    assert!(!clew_voice::wake::installed(&store));
    assert!(!app.voice.wake.is_waiting());
    // The microphone turned on does not try what just failed again.
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(app.voice.wake.download.is_none(), "it failed, and said why");
    app.voice.forget_last_press();
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(!app.voice.mic_on);
    // The switch turned on again does.
    let task = app.update(Message::Voice(VoiceMsg::SetWake(true)));
    assert!(app.voice.wake.error.is_none(), "a new try clears it");
    assert!(app.voice.wake.download.is_some());
    // Turned off: it stops, and whatever it says after is nobody's.
    let _ = app.update(Message::Voice(VoiceMsg::SetWake(false)));
    assert!(app.voice.wake.download.is_none());
    let before = app.status.clone();
    for message in run_task(task) {
        let _ = app.update(message);
    }
    assert_eq!(app.status, before, "a fetch stopped says nothing");
    assert!(app.voice.wake.error.is_none());
    // It lands: waiting begins at once — whatever failed before.
    let _ = app.update(Message::Voice(VoiceMsg::SetWake(true)));
    assert!(app.voice.wake.download.is_some());
    app.voice.wake.failed = Some("the model could not be loaded".into());
    install_wake(&store);
    let _ = app.update(Message::Voice(VoiceMsg::WakeDownloaded(Ok(()))));
    assert!(app.voice.wake.download.is_none());
    assert!(app.voice.wake.is_waiting(), "{}", app.status);
    assert_eq!(app.status, "Waiting for “Hey, Clew”");
    // Here: off and on again fetches nothing, and waits.
    let _ = app.update(Message::Voice(VoiceMsg::SetWake(false)));
    let _ = app.update(Message::Voice(VoiceMsg::SetWake(true)));
    assert!(app.voice.wake.download.is_none());
    assert!(app.voice.wake.is_waiting(), "{}", app.status);
}

/// "Hey, Clew" said with what follows in each of Clew's languages, as a
/// real Whisper model writes it with the window's own hint: Clew's name is
/// found in nine calls of ten or more, whether the language is set or found
/// by Whisper. A call missed only says so and waits for the next; what is
/// written as another word ("Crew 設定を") is not taken for the name, as
/// "Hey crew, let's go" must not be (Whisper Small, synthetic calls in
/// English, French, Japanese and Korean: 26 of 28). Opt-in:
/// `CLEW_NAME_WHISPER` names a multilingual model (Small, the default),
/// `CLEW_NAME_CALLS` a folder of 16-bit mono WAVs named
/// `<language>_….wav`.
#[test]
#[ignore = "needs a real Whisper model and recordings of calls"]
fn real_calls_in_each_language_name_clew() {
    let (Some(model), Some(dir)) = (
        std::env::var_os("CLEW_NAME_WHISPER").map(PathBuf::from),
        std::env::var_os("CLEW_NAME_CALLS").map(PathBuf::from),
    ) else {
        eprintln!("skipped: CLEW_NAME_WHISPER and CLEW_NAME_CALLS not set");
        return;
    };
    let app = scanned_app("name-calls");
    let hint = app.whisper_hint();
    let mut calls: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "wav"))
        .collect();
    calls.sort();
    assert!(!calls.is_empty(), "no recordings in {}", dir.display());
    let mut missed = Vec::new();
    let mut heard = 0;
    for path in &calls {
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let lang = name.split('_').next().unwrap().to_string();
        let (samples, rate) = read_wav(path);
        let audio = clew_voice::audio::prepare(&samples, rate).expect("speech in it");
        for language in [Some(lang.clone()), None] {
            let options = Options {
                language: language.clone(),
                hint: hint.clone(),
                threads: 0,
            };
            let text = app
                .voice
                .transcriber
                .transcribe(&model, &audio, &options, &AtomicBool::new(false))
                .unwrap();
            let named = crate::app::spoken::named_in(&text);
            eprintln!(
                "{name} [{}]: {text:?} -> {named:?}",
                language.as_deref().unwrap_or("found")
            );
            heard += 1;
            if named.is_none() {
                missed.push(format!("{name} [{language:?}]: {text}"));
            }
        }
    }
    eprintln!("named in {}/{heard}", heard - missed.len());
    assert!(missed.len() * 10 <= heard, "{missed:#?}");
}

/// A 16-bit PCM WAV's samples, as -1 to 1, and its rate: mono, or its
/// first channel.
fn read_wav(path: &Path) -> (Vec<f32>, u32) {
    let bytes = std::fs::read(path).unwrap();
    let u16_at = |i: usize| u16::from_le_bytes([bytes[i], bytes[i + 1]]);
    let u32_at =
        |i: usize| u32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
    let (mut at, mut rate, mut channels) = (12, 0, 1);
    while at + 8 <= bytes.len() {
        let size = u32_at(at + 4) as usize;
        let body = at + 8;
        match &bytes[at..at + 4] {
            b"fmt " => {
                channels = u16_at(body + 2) as usize;
                rate = u32_at(body + 4);
            }
            b"data" => {
                let end = (body + size).min(bytes.len());
                let samples = bytes[body..end]
                    .chunks_exact(2 * channels)
                    .map(|frame| i16::from_le_bytes([frame[0], frame[1]]) as f32 / 32768.0)
                    .collect();
                return (samples, rate);
            }
            _ => {}
        }
        at = body + size + size % 2;
    }
    panic!("no data in {}", path.display());
}

/// Waiting as it does on the reader's computer — neither a test's
/// microphone nor its spotter: the system's default audio input, and
/// `clew-speak` found as Clew finds it, with the Keyword Spotter where
/// `CLEW_WAKE_MODEL` says. "Hey, Clew" said to the input within
/// `CLEW_WAKE_WITHIN` seconds (30 unless set) of "waiting" being printed —
/// by a person, or played into it — starts listening. With `CLEW_WAKE_NOT`
/// set, what is said is not the phrase, and waiting goes on. With
/// `CLEW_WAKE_WHISPER` — whisper.cpp's `ggml-tiny.en.bin` — what is said
/// with the call ("Hey, Clew, open Settings") is then listened to and
/// worked out, as it is there: its name heard in it, the call stands, and
/// what followed the name is what is done. Without `CLEW_WAKE_MODEL`, it
/// says so and passes.
#[cfg(unix)]
#[test]
#[ignore = "needs clew-speak on PATH, CLEW_WAKE_MODEL and “Hey, Clew” said to the audio input"]
fn a_real_microphone_wakes_clew() {
    let _turn = wake_turn();
    let Some(from) = std::env::var_os("CLEW_WAKE_MODEL") else {
        eprintln!("skipped: CLEW_WAKE_MODEL names no Keyword Spotter folder");
        return;
    };
    let from = PathBuf::from(from);
    let within: u64 = std::env::var("CLEW_WAKE_WITHIN")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(30);
    let not = std::env::var_os("CLEW_WAKE_NOT").is_some();
    let whisper = std::env::var_os("CLEW_WAKE_WHISPER").map(PathBuf::from);
    let mut app = scanned_app("wake-real");
    let store = own_store(&mut app, "wake-real");
    std::fs::create_dir_all(store.dir()).unwrap();
    // A file, as a download leaves it: a link is not taken for one.
    let place = |real: &std::path::Path, to: &std::path::Path| {
        let real = real.canonicalize().unwrap();
        if std::fs::hard_link(&real, to).is_err() {
            std::fs::copy(&real, to).unwrap();
        }
    };
    match &whisper {
        Some(model) => {
            app.voice.prefs.model = "tiny.en".into();
            place(model, &store.path(app.voice.prefs.model()));
        }
        None => std::fs::write(store.path(app.voice.prefs.model()), b"a model").unwrap(),
    }
    let dir = clew_voice::wake::dir(&store);
    std::fs::create_dir_all(&dir).unwrap();
    for file in clew_voice::wake::MODEL.files {
        place(&from.join(file.name), &dir.join(file.name));
    }
    let spotters = app
        .voice
        .wake
        .spotters
        .clone()
        .expect("clew-speak is not on PATH");
    // Loaded first — some seconds — so that what is said once "waiting" is
    // printed is heard.
    spotters.warm(&dir).unwrap();
    let _ = app.update(Message::Voice(VoiceMsg::SetWake(true)));
    assert!(app.voice.wake.is_waiting(), "{}", app.status);
    eprintln!("waiting for “Hey, Clew”");
    let started = std::time::Instant::now();
    while app.voice.wake.is_waiting() && started.elapsed().as_secs() < within {
        std::thread::sleep(crate::app::wake::STEP);
        wait_step(&mut app);
    }
    let waiting = app.voice.wake.is_waiting();
    let woke = app.voice.mic_on && app.voice.is_listening();
    let failed = app.voice.wake.failed.clone();
    eprintln!(
        "after {:.1} s: {}",
        started.elapsed().as_secs_f32(),
        app.status
    );
    // What was said with the call, listened to until it ends, and worked
    // out.
    if woke && whisper.is_some() {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while app.voice.mic_on && app.voice.heard.is_none() && std::time::Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(100));
            let task = app.update(Message::Voice(VoiceMsg::Tick));
            for message in run_task(task) {
                let _ = app.update(message);
            }
        }
        eprintln!("then: {:?} — {}", app.voice.heard, app.status);
    }
    let listening = app.voice.mic_on;
    let heard = app.voice.heard.clone();
    let waits_again = app.voice.wake.is_waiting();
    let status = app.status.clone();
    // The spotter, which outlives a waiting, let go of — whatever came of
    // it.
    let _ = app.update(Message::Voice(VoiceMsg::SetWake(false)));
    let _ = std::fs::remove_dir_all(store.dir());
    // Waiting that failed is not taken for woken, nor for waiting on.
    assert_eq!(failed, None);
    if not {
        // Never woken — or woken, and what was heard with it found to hold
        // no "Clew": nothing done, and waiting again, saying so.
        let no_call = woke
            && whisper.is_some()
            && !listening
            && waits_again
            && heard.is_none()
            && status == "Didn't hear “Clew”. Waiting for “Hey, Clew”";
        assert!((waiting && !woke) || no_call, "woken: {status}");
        return;
    }
    assert!(woke, "not woken");
    if whisper.is_some() {
        // The call stood: its name was heard, and what followed it is
        // what was done — the name not part of it.
        assert!(listening, "the call was taken for no call");
        let heard = heard.expect("what was said after the call was heard");
        assert!(!heard.text.is_empty());
        assert!(!heard.text.to_lowercase().contains("clew"), "{heard:?}");
    }
}

/// `route` sends heard words where the Lean model does, on every one of the
/// 1152 combinations of facts — so the model's theorems are theorems about
/// it: a stop word is never asked of Ask nor taken for a yes, what is said
/// to a question waiting is never asked, "Bye, Clew" comes first, and every
/// route ends in one step that acts (`verification/Clew/VoiceRoute.lean`).
#[test]
fn where_heard_words_go_is_the_proven_model() {
    use crate::app::voice::{QuestionWord, RouteFacts, Step, route};
    let vectors = include_str!("../../../verification/vectors/voice_route.json");
    let flag = |f: &serde_json::Value, k: &str| f[k].as_bool().unwrap();
    for (facts, want) in clew_core::testutil::lean_cases(vectors, "route") {
        let f = RouteFacts {
            bye: flag(&facts, "bye"),
            stop_listening_said: flag(&facts, "stop_listening_said"),
            empty: flag(&facts, "empty"),
            confirm_waiting: flag(&facts, "confirm_waiting"),
            hush: flag(&facts, "hush"),
            yes_or_no: facts["yes_or_no"].as_bool(),
            to_question: match facts["to_question"].as_str() {
                Some("yes_or_no") => Some(QuestionWord::YesOrNo),
                Some("answer") => Some(QuestionWord::Answer),
                _ => None,
            },
            answer_being_written: flag(&facts, "answer_being_written"),
            run_commands: flag(&facts, "run_commands"),
        };
        let got: Vec<&str> = route(&f)
            .into_iter()
            .map(|step| match step {
                Step::Bye => "bye",
                Step::SayHowToStop => "say_how_to_stop",
                Step::Nothing => "nothing",
                Step::RunWaiting => "run_waiting",
                Step::DeclineWaiting => "decline_waiting",
                Step::Hush => "hush",
                Step::TryCommand => "try_command",
                Step::TryCommandsBackOn => "try_commands_back_on",
                Step::Hold => "hold",
                Step::Ask => "ask",
            })
            .collect();
        let want: Vec<&str> = want
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s.as_str().unwrap())
            .collect();
        assert_eq!(got, want, "route({f:?})");
    }
}

// ------------------------------------------------ told what to do

/// The project's symbols and imports, read as the runtime reads them in a
/// task.
fn index_synchronously(app: &mut App) {
    let files = app.proj.project.as_ref().unwrap().files.clone();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let indexed = app.update(Message::Watch(WatchMsg::SymbolIndexDone {
        stamp: app.stamp(),
        indexed: index::build_indexed(&root, files),
    }));
    settle_imports(app, indexed);
}

/// Two packages added under `src`, `web` using `data`: parts the
/// Architecture page can be gone inside.
fn with_packages(app: &mut App) {
    let root = app.proj.project.as_ref().unwrap().root.clone();
    for dir in ["src/web", "src/data"] {
        std::fs::create_dir_all(root.join(dir)).unwrap();
    }
    for (rel, text) in [
        ("src/web/__init__.py", ""),
        (
            "src/web/views.py",
            "from ..data import orders\nfrom . import forms\n",
        ),
        ("src/web/forms.py", "from ..data import users\n"),
        ("src/data/__init__.py", ""),
        ("src/data/orders.py", "from . import users\nX = 1\n"),
        ("src/data/users.py", "Y = 2\n"),
    ] {
        std::fs::write(root.join(rel), text).unwrap();
    }
    scan_synchronously(app, root);
    index_synchronously(app);
}

/// A file of 120 small functions, `f0` … `f119`, three lines each, open
/// with twenty lines in view.
fn with_a_long_file(app: &mut App) {
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let body: String = (0..120)
        .map(|i| format!("fn f{i}() {{\n    let x = {i};\n}}\n"))
        .collect();
    std::fs::write(root.join("src/long.rs"), body).unwrap();
    scan_synchronously(app, root);
    index_synchronously(app);
    open_synchronously(app, "src/long.rs", None);
    let line_height = app.line_height();
    app.active_viewer_mut().unwrap().viewport_h = 20.0 * line_height;
}

/// Whether what was heard last went to Ask.
fn asked(app: &App) -> bool {
    app.voice
        .heard
        .as_ref()
        .is_some_and(|h| h.outcome == HeardOutcome::Asked)
}

/// The title of the Architecture level shown.
fn arch_level(app: &App) -> String {
    app.proj
        .arch
        .level
        .as_ref()
        .map(|l| l.title.clone())
        .unwrap_or_default()
}

/// "Go to architecture and go inside web": the page, then the part — and
/// out of it again by Back, or up a level; a part that is not there is
/// said to be none, not asked of the model; the page is put away by its
/// name; and said over the code, the page is opened for the part.
#[test]
fn a_part_of_the_architecture_is_gone_inside_when_said() {
    let (mut app, script, _) = voice_app("told-arch", "");
    with_packages(&mut app);
    say_words(&mut app, &script, "Go to architecture and go inside web.");
    assert!(app.proj.arch.showing, "{}", app.status);
    assert_eq!(arch_level(&app), "web", "{}", app.status);
    assert_eq!(app.proj.arch.path.len(), 1);
    assert_eq!(ran(&app), Some("web"));

    // Back is out of the part, the page still up.
    say_words(&mut app, &script, "Go back.");
    assert!(app.proj.arch.showing, "{}", app.status);
    assert!(app.proj.arch.path.is_empty(), "{}", app.status);

    // "Open" with the page up is a part of it, not a file with the word in
    // its path; and up a level by the command of the name.
    say_words(&mut app, &script, "Open data.");
    assert_eq!(arch_level(&app), "data", "{}", app.status);
    say_words(&mut app, &script, "go up");
    assert_eq!(ran(&app), Some("Go Up a Level"), "{}", app.status);
    assert!(app.proj.arch.path.is_empty());

    // From inside one part, another of the whole project's.
    say_words(&mut app, &script, "go inside web");
    say_words(&mut app, &script, "Now go into the data package, please.");
    assert_eq!(arch_level(&app), "data", "{}", app.status);
    assert_eq!(app.proj.arch.path.len(), 1);

    // No part of the name: said so, where the page was, and nothing asked.
    say_words(&mut app, &script, "go inside billing");
    assert!(
        matches!(
            app.voice.heard.as_ref().map(|h| &h.outcome),
            Some(HeardOutcome::Failed(why)) if why.contains("billing")
        ),
        "{:?}",
        app.voice.heard
    );
    assert_eq!(arch_level(&app), "data", "left where it was");
    assert!(app.proj.ask_input.is_empty() && app.proj.ask_turns.is_empty());

    // Put away by its name.
    say_words(&mut app, &script, "Close the architecture.");
    assert!(!app.proj.arch.showing, "{}", app.status);
    assert_eq!(ran(&app), Some("Closed"));

    // Over the code, the page is opened for the part asked for.
    open_synchronously(&mut app, "src/lib.rs", None);
    say_words(&mut app, &script, "Can you go inside the web folder?");
    assert!(app.proj.arch.showing, "{}", app.status);
    assert_eq!(arch_level(&app), "web", "{}", app.status);
}

/// A page over the code is what scrolls while it is there — the code
/// under it stays where it was — and is put away by its name; then the
/// file scrolls: by the screen, to either end, to a line, to a function
/// by its name.
#[test]
fn what_is_read_is_what_scrolls_when_said() {
    let (mut app, script, _) = voice_app("told-scroll", "");
    with_a_long_file(&mut app);
    let line_height = app.line_height();
    let scroll = |app: &App| app.active_viewer().unwrap().scroll_y;
    let _ = app.update(Message::Overview(OverviewMsg::Show));
    assert!(app.proj.overview.showing);
    let caret = caret_line(&app);

    for (said, did) in [
        ("Scroll down.", "Scroll Down"),
        ("scroll down 10 lines", "Scroll Down"),
        ("Scroll down a bit.", "Scroll Down"),
        ("page up", "Scroll Up"),
        ("Page down.", "Scroll Down"),
        ("Scroll to the bottom.", "Scroll to Bottom"),
        ("scroll down to the bottom of the page", "Scroll to Bottom"),
        ("Go to the top.", "Scroll to Top"),
    ] {
        say_words(&mut app, &script, said);
        assert_eq!(ran(&app), Some(did), "{said}: {}", app.status);
        assert!(app.proj.overview.showing, "{said}");
        assert_eq!(scroll(&app), 0.0, "{said}: the code under the page");
        assert_eq!(caret_line(&app), caret, "{said}");
    }
    say_words(&mut app, &script, "Close the overview.");
    assert!(!app.proj.overview.showing, "{}", app.status);
    assert_eq!(ran(&app), Some("Closed"));
    // Or by asking for the code under it.
    let _ = app.update(Message::Overview(OverviewMsg::Show));
    say_words(&mut app, &script, "Back to the code.");
    assert!(!app.proj.overview.showing, "{}", app.status);

    // The file, now that it is what is read.
    say_words(&mut app, &script, "scroll down a bit");
    assert_eq!(scroll(&app), 19.0 * line_height, "{}", app.status);
    say_words(&mut app, &script, "Scroll to the bottom.");
    assert_eq!(ran(&app), Some("Go to End of File"), "{}", app.status);
    assert_eq!(
        caret_line(&app),
        Some(app.active_viewer().unwrap().lines.len())
    );
    say_words(&mut app, &script, "scroll up to the top");
    assert_eq!(caret_line(&app), Some(1), "{}", app.status);
    say_words(&mut app, &script, "Go to the end.");
    assert_eq!(ran(&app), Some("Go to End of File"), "{}", app.status);

    // To a function by its name, said as people say it.
    say_words(&mut app, &script, "Scroll down to function f3.");
    assert_eq!(ran(&app), Some("f3"), "{}", app.status);
    assert_eq!(caret_line(&app), Some(10));
    say_words(&mut app, &script, "go to the f7 function");
    assert_eq!(ran(&app), Some("f7"), "{}", app.status);
    assert_eq!(caret_line(&app), Some(22));
    say_words(&mut app, &script, "Show me f11.");
    assert_eq!(caret_line(&app), Some(34), "{}", app.status);
    // To a line, with what is only said around a request.
    say_words(&mut app, &script, "Can you go to line 3, please?");
    assert_eq!(caret_line(&app), Some(3), "{}", app.status);
    say_words(&mut app, &script, "scroll to line 40");
    assert_eq!(caret_line(&app), Some(40), "{}", app.status);

    // A line said with a page up: the page put away for it.
    let _ = app.update(Message::Overview(OverviewMsg::Show));
    say_words(&mut app, &script, "go to line 12");
    assert!(!app.proj.overview.showing, "{}", app.status);
    assert_eq!(caret_line(&app), Some(12));
}

/// Things asked one after another are done in turn, the second of the
/// file the first opens; a question that only has an "and" in it is still
/// one question.
#[test]
fn things_asked_one_after_another_are_done_in_turn() {
    let (mut app, script, _) = voice_app("told-chain", "");
    index_synchronously(&mut app);
    open_synchronously(&mut app, "notes.txt", None);
    say_words(&mut app, &script, "Open lib.rs and go to line 4.");
    assert_eq!(
        app.active_viewer().map(|v| v.rel.as_str()),
        Some("src/lib.rs"),
        "{}",
        app.status
    );
    assert_eq!(caret_line(&app), Some(4), "{}", app.status);
    assert!(app.voice.then.is_none(), "nothing left to do");

    say_words(
        &mut app,
        &script,
        "Show the overview, then close the overview.",
    );
    assert!(!app.proj.overview.showing, "{}", app.status);
    assert_eq!(ran(&app), Some("Closed"));

    for question in [
        "Find where the x and y are added.",
        "What does origin return, and who calls it?",
    ] {
        say_words(&mut app, &script, question);
        assert!(asked(&app), "{question}: {}", app.status);
        assert!(app.voice.then.is_none(), "{question}");
        app.proj.ask_input.clear();
    }
}

/// A word said to no one, with no conversation it could answer in, is not
/// sent to the model as a question.
#[test]
fn a_word_to_no_one_is_not_asked() {
    let (mut app, script, _) = voice_app("told-nothing", "");
    // Nothing on screen for "never mind" to put away.
    app.ask_view = AskView::Hidden;
    app.put_away_page();
    app.tutorial = None;
    for said in ["Never mind.", "Okay, thanks.", "Yes.", "Thank you!"] {
        say_words(&mut app, &script, said);
        assert!(app.voice.heard.is_none(), "{said}: {:?}", app.voice.heard);
        assert!(app.proj.ask_input.is_empty(), "{said}");
        assert!(app.proj.ask_turns.is_empty() && app.proj.ask_queue.is_empty());
    }
    // Something asked is.
    say_words(&mut app, &script, "Thanks, and what does origin return?");
    assert!(asked(&app), "{}", app.status);
}

/// "Explain All" said while a pass runs is said to be running: it is not
/// offered then, and was sent to the model as a question.
#[test]
fn explain_all_said_while_it_runs_is_not_asked() {
    let (mut app, script, _) = voice_app("told-explaining", "");
    app.proj.explain.running = true;
    say_words(&mut app, &script, "Explain all.");
    assert!(
        matches!(
            app.voice.heard.as_ref().map(|h| &h.outcome),
            Some(HeardOutcome::Failed(_))
        ),
        "{:?}",
        app.voice.heard
    );
    assert!(app.proj.ask_input.is_empty() && app.proj.ask_turns.is_empty());
}

/// Typed into Ask, what is plainly a thing to do in the window is done,
/// not asked: a command by its name, a phrase with a value, several
/// joined. What costs something, spends on a model, or is Ask's own is
/// left to the conversation, and a question is still a question.
#[test]
fn a_command_typed_into_ask_is_done() {
    let mut app = scanned_app("told-typed");
    with_packages(&mut app);
    let typed = |app: &mut App, text: &str| {
        app.proj.ask_input = text.into();
        let task = app.update(Message::Ask(AskMsg::Submit));
        let pane = app.proj.active;
        if let Some(req) = app.proj.link.pane_pending[pane] {
            let open = app.proj.link.pane_opening[pane]
                .clone()
                .filter(|o| o.req == req)
                .expect("the pane's open is kept");
            land_active_load(app, open.abs, open.target);
        }
        drop(task);
    };
    typed(&mut app, "go to overview");
    assert!(app.proj.overview.showing, "{}", app.status);
    assert!(app.proj.ask_input.is_empty(), "the field is cleared");
    assert!(app.proj.ask_turns.is_empty(), "and nothing was asked");
    typed(&mut app, "close the overview");
    assert!(!app.proj.overview.showing, "{}", app.status);

    typed(&mut app, "open lib.rs and go to line 4");
    assert_eq!(
        app.active_viewer().map(|v| v.rel.as_str()),
        Some("src/lib.rs"),
        "{}",
        app.status
    );
    assert_eq!(
        app.active_viewer().and_then(|v| v.caret).map(|c| c.0 + 1),
        Some(4),
        "{}",
        app.status
    );

    typed(&mut app, "go to architecture and go inside web");
    assert!(app.proj.arch.showing, "{}", app.status);
    assert_eq!(arch_level(&app), "web", "{}", app.status);
    assert!(app.proj.ask_turns.is_empty() && app.proj.ask_input.is_empty());
    typed(&mut app, "go back");
    assert!(app.proj.arch.path.is_empty() && app.proj.arch.showing);

    // Left to the conversation.
    for text in [
        "explain all",
        "what does origin return?",
        "new session",
        "search for where the settings are loaded and parsed",
        "go inside billing",
        "why is the overview empty",
    ] {
        assert!(app.typed_command(text).is_none(), "{text}");
    }
    assert!(!app.proj.explain.running);
}

/// A command waiting for its yes does not keep the microphone listening
/// for good: with nothing said for as long as ends any listening Clew was
/// called to, it waits for its name again — and the command is not run
/// for a yes said to something else, later.
#[test]
fn a_yes_never_said_does_not_keep_the_microphone_open() {
    use crate::app::wake::IDLE;
    let (_turn, mut app, _script, _, _) =
        wake_app("wake-idle-confirm", "Hey, Clew, open settings", 1);
    assert!(!wait_step(&mut app));
    assert!(wait_step(&mut app));
    app.voice.confirm = Some(crate::app::voice::Waiting::Command("Settings".into()));
    // A moment is no while: listening, the question still open.
    let _ = app.update(Message::Voice(VoiceMsg::Tick));
    assert!(app.voice.is_listening() && app.voice.confirm.is_some());
    app.voice.wake.last_said = std::time::Instant::now() - IDLE - std::time::Duration::from_secs(1);
    let _ = app.update(Message::Voice(VoiceMsg::Tick));
    assert!(
        !app.voice.mic_on && app.voice.wake.is_waiting(),
        "{}",
        app.status
    );
    assert!(app.voice.confirm.is_none(), "not run for a later yes");
}

/// The voice key listening, and "Hey, Clew" turned on meanwhile: it
/// listens on, what is said done — and waits for the name once it is
/// turned off.
#[test]
fn hey_clew_turned_on_while_listening_waits_once_it_is_turned_off() {
    let _turn = wake_turn();
    let (mut app, script, _) = voice_app("wake-after-key", "open settings");
    install_wake(app.voice.store.as_ref().unwrap());
    app.voice.wake.spotters = Some(Arc::new(Spots::default()));
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(app.voice.is_listening(), "{}", app.status);
    let _ = app.update(Message::Voice(VoiceMsg::SetWake(true)));
    assert!(!app.voice.wake.is_waiting(), "listening: it waits after");
    script.lock().unwrap().silence = Some(END_SILENCE + 0.1);
    let task = app.update(Message::Voice(VoiceMsg::Tick));
    script.lock().unwrap().silence = None;
    for message in run_task(task) {
        let _ = app.update(message);
    }
    assert!(app.settings.open, "what was said is done");
    assert!(app.voice.mic_on && app.voice.is_listening(), "ended by it");
    assert!(!app.voice.wake.is_waiting());
    app.voice.forget_last_press();
    let _ = app.update(Message::Voice(VoiceMsg::Toggle));
    assert!(!app.voice.mic_on);
    assert!(app.voice.wake.is_waiting(), "{}", app.status);
}

/// The Architecture page's boxes — drawn on a canvas, where no code of
/// jump mode's reached — have one each: typed, the box is picked, as a
/// click on it picks it; and typed again, the box picked, the part is gone
/// inside, as a second click goes. (With `JUMP_SHOT` set, the page is
/// saved there with its codes, to look at.)
#[test]
fn a_box_of_the_architecture_is_picked_and_gone_inside_by_its_code() {
    let (mut app, script, _) = voice_app("jump-arch", "");
    with_packages(&mut app);
    app.window_width = 1280.0;
    app.window_height = 860.0;
    app.ask_view = AskView::Hidden;
    say_words(&mut app, &script, "Go to architecture.");
    assert!(app.proj.arch.showing, "{}", app.status);
    assert!(app.proj.arch.path.is_empty());
    // The codes up, as the window deals them.
    let jump = |app: &mut App, shot: Option<&str>| -> Vec<(String, Message)> {
        let _ = app.update(Message::Editor(EditorMsg::RunAction(
            crate::keymap::Action::Jump,
        )));
        assert!(app.jump.is_some(), "{}", app.status);
        if let Some(shots) = std::env::var_os("JUMP_SHOT").map(PathBuf::from)
            && let Some(name) = shot
        {
            crate::ui::tests::shoot_window(app, &shots, name);
        }
        crate::ui::tests::draw_window(app);
        let dealt = crate::ui::jump::dealt(app.main_window);
        let codes: std::collections::HashSet<&str> =
            dealt.iter().map(|(c, _)| c.as_str()).collect();
        assert_eq!(codes.len(), dealt.len(), "each code is another");
        dealt
    };
    let typed = |app: &mut App, code: &str| {
        for c in code.chars() {
            let _ = app.handle_key(
                iced::keyboard::Key::Character(c.to_string().into()),
                iced::keyboard::Modifiers::empty(),
            );
        }
        assert!(app.jump.is_none(), "{}", app.status);
    };
    let level = app.proj.arch.level.clone().expect("the level shown");
    let part = level.nodes.iter().position(|n| n.enter.is_some());
    let part = part.expect("a box with a way in");
    // Every box has a code, which picks it.
    let dealt = jump(&mut app, Some("j06-the-architecture"));
    for n in 0..level.nodes.len() {
        let picks = |m: &Message| matches!(m, Message::Arch(ArchMsg::Point(Some(k))) if *k == n);
        assert!(dealt.iter().any(|(_, m)| picks(m)), "box {n}: {dealt:?}");
    }
    let enters = |m: &Message| matches!(m, Message::Arch(ArchMsg::Enter(_)));
    assert!(!dealt.iter().any(|(_, m)| enters(m)), "{dealt:?}");
    let (code, _) = dealt
        .iter()
        .find(|(_, m)| matches!(m, Message::Arch(ArchMsg::Point(Some(k))) if *k == part))
        .expect("the box's code")
        .clone();
    typed(&mut app, &code);
    assert_eq!(app.proj.arch.pointed, Some(part), "{}", app.status);
    assert!(app.proj.arch.path.is_empty(), "picked, not gone into");
    // The same code again, the box picked.
    let dealt = jump(&mut app, None);
    let again = dealt.iter().find(|(c, _)| *c == code);
    assert!(
        matches!(again, Some((_, Message::Arch(ArchMsg::Enter(k)))) if *k == part),
        "the picked box's code goes inside: {dealt:?}"
    );
    typed(&mut app, &code);
    assert_eq!(app.proj.arch.path.len(), 1, "gone inside: {}", app.status);
}

/// A yes to a command waiting for one is weighed for what it goes on to
/// say. Taken back — "Okay, never mind", "Okay, wait" — it is a no: the
/// command ran, for the "okay" the sentence opens with. Going on to ask
/// for something else, that is what was said, and the command is put
/// away; joined to the yes — "Yes, and then …" — it is done after the
/// command.
#[test]
fn a_yes_that_goes_on_is_weighed_for_what_it_goes_on_to_say() {
    // A bookmark, and "remove" said of it: it waits for a yes.
    let waiting = |tag: &str| {
        let (mut app, script, _) = voice_app(tag, "");
        let root = app.proj.project.as_ref().unwrap().root.clone();
        let seed = vec![bookmarks::Bookmark {
            rel: "src/lib.rs".into(),
            line: 3,
            preview: "fn".into(),
            note: None,
        }];
        bookmarks::save(&root, &seed).unwrap();
        app.proj.bookmarks = bookmarks::load(&root);
        let _ = app.update(Message::Window(WindowMsg::SidebarTabPicked(
            SidebarTab::Notes,
        )));
        say_words(&mut app, &script, "remove src/lib.rs 3");
        assert!(app.voice.confirm.is_some(), "{}", app.status);
        // A file to go to a line of, opened by the reader meanwhile.
        index_synchronously(&mut app);
        open_synchronously(&mut app, "src/lib.rs", None);
        assert!(app.voice.confirm.is_some(), "put away by a file opened");
        (app, script)
    };
    for (i, (answer, removes)) in [
        ("Okay, never mind.", false),
        ("OK, cancel.", false),
        ("Okay, no.", false),
        ("Okay, wait.", false),
        ("Sure, go ahead.", true),
        ("Yes, do it now.", true),
    ]
    .into_iter()
    .enumerate()
    {
        let (mut app, script) = waiting(&format!("told-yes-goes-on-{i}"));
        say_words(&mut app, &script, answer);
        assert!(app.voice.confirm.is_none(), "{answer}");
        assert_eq!(
            app.proj.bookmarks.is_empty(),
            removes,
            "{answer}: {}",
            app.status
        );
    }
    // Something else asked for, not joined to the yes: that is done, and
    // the bookmark stays.
    let (mut app, script) = waiting("told-yes-instead");
    say_words(&mut app, &script, "Okay, go to line 2.");
    assert_eq!(caret_line(&app), Some(2), "{}", app.status);
    assert_eq!(app.proj.bookmarks.len(), 1, "removed for the okay");
    assert!(app.voice.confirm.is_none());
    // Joined to it: the bookmark goes, and then the line is gone to.
    let (mut app, script) = waiting("told-yes-and-then");
    say_words(&mut app, &script, "Yes, and then go to line 4.");
    assert!(app.proj.bookmarks.is_empty(), "{}", app.status);
    assert_eq!(caret_line(&app), Some(4), "{}", app.status);
    assert!(app.voice.then.is_none(), "nothing left to do");
}

/// What is asked for after a command that asks first waits for its yes
/// with it, and is done once it is said — it was dropped, with nothing
/// said of it. A no, or something else said, lets it go with the command.
#[test]
fn what_follows_a_command_that_asks_waits_for_its_yes() {
    let (mut app, script, _) = voice_app("told-chain-asks", "");
    index_synchronously(&mut app);
    open_synchronously(&mut app, "src/lib.rs", None);
    let said = "Go to line 2, then start debugging, then show the overview.";
    say_words(&mut app, &script, said);
    assert_eq!(caret_line(&app), Some(2), "{}", app.status);
    assert_eq!(
        app.voice.confirm.as_ref().map(|w| w.said()),
        Some("Debug"),
        "{}",
        app.status
    );
    assert!(!app.proj.overview.showing, "done over the question");
    assert!(app.voice.then.is_some(), "the rest waits with it");
    say_words(&mut app, &script, "Yes.");
    assert!(app.proj.overview.showing, "{}", app.status);
    assert!(app.voice.then.is_none());

    app.put_away_page();
    say_words(&mut app, &script, said);
    say_words(&mut app, &script, "No.");
    assert!(app.voice.confirm.is_none() && app.voice.then.is_none());
    assert!(!app.proj.overview.showing, "done after a no");

    say_words(&mut app, &script, said);
    say_words(&mut app, &script, "go to line 1");
    assert_eq!(caret_line(&app), Some(1));
    assert!(app.voice.confirm.is_none() && app.voice.then.is_none());
    assert!(
        !app.proj.overview.showing,
        "done after the question was put away"
    );
}

/// A question joined to a command is asked once the command is done: it
/// was said not to be doable, and never asked.
#[test]
fn a_question_joined_to_a_command_is_asked() {
    let (mut app, script, _) = voice_app("told-chain-question", "");
    index_synchronously(&mut app);
    open_synchronously(&mut app, "notes.txt", None);
    say_words(
        &mut app,
        &script,
        "Open lib.rs and show me where the point is made.",
    );
    assert_eq!(
        app.active_viewer().map(|v| v.rel.as_str()),
        Some("src/lib.rs"),
        "{}",
        app.status
    );
    assert!(asked(&app), "{}", app.status);
    assert_eq!(app.proj.ask_input, "show me where the point is made");
    assert!(app.proj.ask_spoken);
    assert!(app.voice.then.is_none());
}

/// What is joined to a search is done after it, not searched for: "search
/// for needle and show the overview" searched the project for "needle and
/// show the overview". It waits for the search, whose results it may be
/// of. Words to look for that only have an "and" in them are still what
/// is searched for.
#[test]
fn what_is_joined_to_a_search_is_not_searched_for() {
    let (mut app, script, _) = voice_app("told-search-joined", "");
    index_synchronously(&mut app);
    open_synchronously(&mut app, "src/lib.rs", None);
    say_words(
        &mut app,
        &script,
        "Search for needle and show the overview.",
    );
    assert_eq!(app.proj.search.query, "needle", "{}", app.status);
    assert!(app.proj.search.running, "{}", app.status);
    assert!(!app.proj.overview.showing, "before the search has ended");
    let (root, files) = {
        let project = app.proj.project.as_ref().unwrap();
        (project.root.clone(), project.files.clone())
    };
    let result = search::search_in(
        &root,
        files,
        search::SearchOptions {
            query: "needle".to_string(),
            ..Default::default()
        },
    );
    let _ = app.update(Message::Nav(NavMsg::SearchDone {
        stamp: app.stamp(),
        seq: app.proj.search_seq,
        result: search::SearchReport {
            hits: result.hits,
            error: result.error,
            skipped: Vec::new(),
        },
    }));
    assert!(app.proj.overview.showing, "{}", app.status);
    assert!(app.voice.then.is_none());
    app.put_away_page();
    for (said, query) in [
        ("Search for salt and pepper.", "salt and pepper"),
        ("Search for open and close.", "open and close"),
    ] {
        say_words(&mut app, &script, said);
        assert_eq!(app.proj.search.query, query, "{}", app.status);
        assert!(app.voice.then.is_none(), "{said}");
    }
}

/// In Chinese a question is no few words to find — counted by its spaces
/// it was one word, and went to the find bar — and "带我看看…", the
/// everyday "show me …", starts no walkthrough, which spends on a model
/// unasked.
#[test]
fn a_question_in_chinese_is_not_words_to_find() {
    crate::i18n::with_lang(crate::i18n::Lang::Zh, || {
        let (mut app, script, _) = voice_app("told-zh-question", "");
        index_synchronously(&mut app);
        open_synchronously(&mut app, "src/lib.rs", None);
        say_words(&mut app, &script, "查找总价在哪里计算的");
        assert!(asked(&app), "{}", app.status);
        assert!(!app.proj.find.open, "{}", app.status);
        app.proj.ask_input.clear();
        // A word to find is found.
        say_words(&mut app, &script, "查找 origin");
        assert!(app.proj.find.open, "{}", app.status);
        assert_eq!(app.proj.find.query, "origin");
        say_words(&mut app, &script, "带我看看架构");
        assert!(app.proj.walk.generating.is_none(), "{}", app.status);
        assert!(asked(&app), "{}", app.status);
    });
}

/// What is said is asked alone. A draft the reader is writing in Ask stays
/// theirs, in the field: it was sent with what was said, as one question
/// said aloud. And what was said before and could not be asked, still in
/// the field, is said anew by what is said now — not asked with it.
#[test]
fn what_is_said_is_asked_apart_from_what_is_being_written() {
    let (mut app, script, _) = voice_app("voice-draft", "");
    // No key: what was said waits in the field.
    say_words(&mut app, &script, "Where is the origin defined?");
    assert_eq!(app.proj.ask_input, "Where is the origin defined?");
    say_words(&mut app, &script, "What calls origin?");
    assert_eq!(app.proj.ask_input, "What calls origin?", "asked joined");
    assert!(app.proj.ask_spoken);
    // A draft typed there is the reader's, asked or not.
    app.proj.ask_input = "why does parse skip".into();
    app.proj.ask_spoken = false;
    say_words(&mut app, &script, "What calls origin?");
    assert_eq!(app.proj.ask_input, "why does parse skip");
    assert!(!app.proj.ask_spoken);
    assert!(app.proj.ask_turns.is_empty());
    app.llm_config_cache = Some(Some(unreachable_llm()));
    let _rx = attach_server(&mut app);
    say_words(&mut app, &script, "What calls origin?");
    let turn = app.proj.ask_turns.last().expect("asked");
    assert_eq!(turn.question, "What calls origin?");
    assert!(turn.spoken);
    assert_eq!(app.proj.ask_input, "why does parse skip");
    assert!(!app.proj.ask_spoken);
    // And a question that could not be answered after all, the field
    // holding the draft: kept, first of those still to ask, held — it was
    // dropped, in no turn, no queue and not the field.
    app.return_question("Who calls origin?".into(), true);
    assert_eq!(app.proj.ask_input, "why does parse skip");
    assert_eq!(
        app.proj.ask_queue.first(),
        Some(&("Who calls origin?".to_string(), true))
    );
    assert!(app.proj.ask_queue_held);
    // The field empty, it goes back there.
    app.proj.ask_input.clear();
    app.return_question("Why?".into(), false);
    assert_eq!(app.proj.ask_input, "Why?");
}

/// A speech model still loaded as Clew quits does not end it in a crash.
/// whisper's Metal backend is torn down as the process exits, and aborts
/// when a model's buffers are still there — and the model is kept loaded
/// for as long as Clew runs: every quit after something was said was
/// "Clew quit unexpectedly". Needs a real model, and so is run by hand:
/// `CLEW_TEST_WHISPER_MODEL=<a ggml model> cargo test -- --ignored
/// a_model_still_loaded_does_not_abort_the_exit`.
#[test]
#[ignore = "needs a whisper model: CLEW_TEST_WHISPER_MODEL=<a ggml model>"]
fn a_model_still_loaded_does_not_abort_the_exit() {
    let model = std::env::var_os("CLEW_TEST_WHISPER_MODEL").expect("CLEW_TEST_WHISPER_MODEL");
    // In a process of its own: it is that process's end that is tested.
    let ended = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "app::tests::voice::load_a_model_and_leave",
        ])
        .env("CLEW_TEST_WHISPER_MODEL", model)
        .output()
        .unwrap();
    assert!(
        ended.status.success(),
        "{:?}\n{}",
        ended.status,
        String::from_utf8_lossy(&ended.stderr)
    );
    let said = String::from_utf8_lossy(&ended.stdout);
    assert!(said.contains("1 passed"), "{said}");
}

/// A model loaded, something heard with it, and the process left to end
/// with it loaded ([`a_model_still_loaded_does_not_abort_the_exit`]).
#[test]
#[ignore = "run by a_model_still_loaded_does_not_abort_the_exit"]
fn load_a_model_and_leave() {
    let Some(model) = std::env::var_os("CLEW_TEST_WHISPER_MODEL") else {
        return;
    };
    let heard = crate::app::voice::whisper_hears(Path::new(&model), &vec![0.0; 16_000]);
    assert!(heard.is_ok(), "{heard:?}");
}
