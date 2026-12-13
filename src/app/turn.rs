//! When a speaker has finished: Smart Turn ([`clew_voice::turn`]) judges
//! each pause while listening.
//!
//! Without it, listening ends after a fixed pause ([`END_SILENCE`]): long
//! enough not to cut most people off mid-thought. With it, a short pause
//! ([`JUDGE_AFTER`]) is judged, and a turn that sounds unfinished — a
//! pause to think — is waited for longer, up to [`HOLD_FOR`]
//! ([`wait_for`]). Whatever goes wrong with the model — not downloaded,
//! `clew-speak` missing, an answer too slow or none — listening ends as it
//! would without it.
//!
//! A verdict never ends listening sooner than it ends without the model.
//! It did twice. First by itself, the moment the model was more sure than
//! not, a third of a second into the pause: a breath between two halves of
//! a sentence ended it, the first half was sent as the question, and —
//! listening for one thing said — the microphone closed on the rest. Then
//! after a shorter pause, 0.8 s for a turn it was sure had finished: but
//! the model hears a turn finished at most pauses, mid-sentence too — at
//! two of three of 192 measured, in sentences a synthesized voice said and
//! paused in — and of 126 such sentences paused for 0.9 s it cut off every
//! second one, none of which the fixed pause cuts. What it is good for is
//! the other verdict: of those paused for longer than the fixed pause it
//! kept a third from being cut.
//!
//! The wait is not what it costs to act on what was said: what was heard
//! so far is worked out from [`AHEAD_AFTER`] into the pause, while it is
//! waited out ([`App::hear_ahead`](crate::App)), and is ready, or nearly,
//! when the pause ends it.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use clew_voice::turn::{self as smart, Judges, MODEL};
use iced::Task;

use crate::app::voice::{Claim, ClaimedFor, END_SILENCE, ModelDownload, StopOnDrop, VoiceMsg};
use crate::*;

/// A pause after speech this long is judged: early, so the verdict is here
/// well before the pause could end.
pub(crate) const JUDGE_AFTER: f32 = 0.3;
/// A turn judged unfinished is waited for this long, before listening
/// ends all the same.
pub(crate) const HOLD_FOR: f32 = 3.0;
/// How sure the model must be that the speaker is done for the pause to
/// end as it would without it — less sure than this, it is waited for
/// ([`HOLD_FOR`]).
pub(crate) const DONE: f32 = 0.5;
/// A pause after speech this long, and what was said so far starts being
/// worked out, while the pause is waited out: people pause this long
/// between two halves of a sentence, and go on — what was worked out is
/// then dropped — but past it most have finished, and what they said is
/// ready when the pause ends it.
pub(crate) const AHEAD_AFTER: f32 = 0.5;

/// How long a pause is waited out before it ends listening, given how
/// likely the model found it — `p`, 0 to 1 — that the speaker is done:
/// [`END_SILENCE`] with no verdict, as without the model, and for a turn
/// that sounds finished — never sooner, however sure the model is: it is
/// as sure of half of the pauses people make mid-sentence — and
/// [`HOLD_FOR`] for a turn that sounds unfinished.
pub(crate) fn wait_for(p: Option<f32>) -> f32 {
    match p {
        Some(p) if p < DONE => HOLD_FOR,
        Some(_) | None => END_SILENCE,
    }
}

/// How long the model stays loaded with nothing asked of it.
pub(crate) const IDLE: Duration = Duration::from_secs(300);

/// What judges a pause: `clew-speak turn` ([`Judges`]), or a test's.
pub(crate) trait Judging: Send + Sync {
    /// Load the model in `file`, so the first pause is judged at once.
    fn warm(&self, file: &Path) -> Result<(), String>;
    /// How likely it is, 0 to 1, that the speaker of `samples` (16 kHz)
    /// has finished.
    fn judge(&self, file: &Path, samples: &[f32]) -> Result<f32, String>;
}

impl Judging for Judges {
    fn warm(&self, file: &Path) -> Result<(), String> {
        Judges::warm(self, file)
    }
    fn judge(&self, file: &Path, samples: &[f32]) -> Result<f32, String> {
        Judges::judge(self, file, samples)
    }
}

/// The one `clew-speak turn` of this process, shared by its windows — if
/// `clew-speak` is beside Clew. The model is let go after [`IDLE`] with
/// nothing asked of it.
static JUDGES: LazyLock<Option<Arc<Judges>>> = LazyLock::new(|| {
    let judges = Arc::new(Judges::new(clew_core::embed::local::program()?));
    let idle = judges.clone();
    let _ = std::thread::Builder::new()
        .name("clew-turn-idle".into())
        .spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs(30));
                idle.stop_if_idle(IDLE);
            }
        });
    Some(judges)
});

/// Smart Turn's state in a window.
pub(crate) struct TurnState {
    /// What judges a pause; `None` when `clew-speak` is not beside Clew.
    pub(crate) judges: Option<Arc<dyn Judging>>,
    pub(crate) download: Option<ModelDownload>,
    /// Why the model could not be fetched ([`App::fetch_turn_model`]): it
    /// is not fetched again until Clew is opened again.
    pub(crate) error: Option<String>,
    /// While listening: the pause being judged.
    pub(crate) pause: Pause,
}

impl TurnState {
    pub(crate) fn new() -> Self {
        Self {
            judges: JUDGES.clone().map(|j| j as Arc<dyn Judging>),
            download: None,
            error: None,
            pause: Pause::default(),
        }
    }
}

/// The pause being judged, while listening.
#[derive(Debug, Default)]
pub(crate) struct Pause {
    /// Which listening this is, and which pause of it: an answer about an
    /// earlier one is dropped.
    pub(crate) listen: u64,
    pub(crate) number: u64,
    /// The quiet last read: less of it now is speech come back — a pause
    /// of its own, judged afresh.
    last_quiet: Option<f32>,
    asked: bool,
    /// How likely the model found it that the speaker is done, 0 to 1;
    /// `None` until it answers, and when it could not.
    verdict: Option<f32>,
    /// The model this listening judges with, found as it began: its file is
    /// not looked for again on every tick.
    model: Option<PathBuf>,
}

impl App {
    /// The model's file, when it is here, is not being downloaded or
    /// removed (in any window), and something can run it.
    pub(crate) fn turn_model(&self) -> Option<PathBuf> {
        let store = self.voice.store.as_ref()?;
        self.voice.turn.judges.as_ref()?;
        let file = smart::path(store);
        (!crate::app::voice::downloading(&file) && smart::installed(store)).then_some(file)
    }

    /// Listening began: its pauses are judged afresh, and the model loads
    /// meanwhile — off this thread — so the first is judged at once.
    pub(crate) fn turn_listening_began(&mut self) {
        let model = self.turn_model();
        let pause = &mut self.voice.turn.pause;
        *pause = Pause {
            listen: pause.listen + 1,
            model: model.clone(),
            ..Pause::default()
        };
        // What was worked out ahead was of what the microphone heard
        // before.
        self.drop_ahead();
        if let (Some(file), Some(judges)) = (model, self.voice.turn.judges.clone()) {
            std::thread::Builder::new()
                .name("clew-turn-warm".into())
                .spawn(move || {
                    let _ = judges.warm(&file);
                })
                .ok();
        }
    }

    /// Whether `quiet` — seconds of it since the speaker last spoke, `None`
    /// before they have — ends listening; and the judgement to ask for, if
    /// this pause is long enough to be judged and has not been.
    pub(crate) fn pause_ends(&mut self, quiet: Option<f32>) -> (bool, Task<Message>) {
        let Some(quiet) = quiet else {
            return (false, Task::none());
        };
        let pause = &mut self.voice.turn.pause;
        if pause.last_quiet.is_some_and(|last| quiet < last) {
            pause.number += 1;
            pause.asked = false;
            pause.verdict = None;
        }
        pause.last_quiet = Some(quiet);
        let (Some(_), Some(judges)) = (&pause.model, self.voice.turn.judges.clone()) else {
            return (quiet >= END_SILENCE, Task::none());
        };
        // Waited out as long as what the model heard asks: no verdict ends
        // it by itself.
        let ends = quiet >= wait_for(pause.verdict);
        if ends || pause.asked || quiet < JUDGE_AFTER {
            return (ends, Task::none());
        }
        pause.asked = true;
        let (listen, number) = (pause.listen, pause.number);
        // Still here now — not being removed, say, in another window — or
        // the pause is waited out without it.
        let Some(file) = self.turn_model() else {
            return (false, Task::none());
        };
        // What was heard, as it was heard: made into the model's rate off
        // this thread.
        let (heard, rate) = self
            .voice
            .listening_now()
            .map(|l| l.recent(smart::SECONDS))
            .unwrap_or_default();
        let task = Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let samples = clew_voice::audio::resample(&heard, rate, smart::RATE);
                    judges.judge(&file, &samples)
                })
                .await
                .unwrap_or_else(|_| {
                    Err(tr!("{model} failed unexpectedly", model = MODEL.name).to_string())
                })
            },
            move |result| {
                Message::Voice(VoiceMsg::Judged {
                    listen,
                    pause: number,
                    result,
                })
            },
        );
        (false, task)
    }

    /// What the model said of pause `number` of listening `listen`: kept
    /// if it is still the pause, which is then waited out as long as it
    /// asks ([`wait_for`]) — and ends listening now if it has already
    /// lasted that long, the model slow to answer.
    pub(crate) fn on_judged(
        &mut self,
        listen: u64,
        number: u64,
        result: Result<f32, String>,
    ) -> Task<Message> {
        // A pause it could not judge is waited out as without it. An
        // earlier listening's is over and done with.
        let this_listening = self.voice.turn.pause.listen == listen;
        let p = result.ok();
        // Spoken again since the last tick: the pause judged is over, though
        // no tick has said so yet.
        let quiet_now = self
            .voice
            .listening_now()
            .and_then(|l| l.silence_after_speech());
        let listening = self.voice.is_listening();
        let pause = &mut self.voice.turn.pause;
        if !listening || !this_listening || pause.number != number {
            return Task::none();
        }
        if quiet_now
            .zip(pause.last_quiet)
            .is_some_and(|(now, last)| now < last)
        {
            return Task::none();
        }
        pause.verdict = p;
        // Only a turn that sounds finished ends here: one that does not, or
        // one not judged, is the tick's to end, as it was.
        let finished = p.is_some_and(|p| p >= DONE);
        if finished && quiet_now.is_some_and(|quiet| quiet >= wait_for(p)) {
            return self.update(Message::Voice(VoiceMsg::Stop));
        }
        Task::none()
    }

    /// Smart Turn's download ended. Here, pauses are judged with it;
    /// failed, they end what is said as they did without it, and it is
    /// fetched again the next time Clew is opened. Neither is the reader's
    /// to act on: nothing is said of it.
    pub(crate) fn on_turn_fetched(&mut self, result: Result<(), String>) {
        if self.voice.turn.download.take().is_some() {
            self.voice.turn.error = result.err();
        }
    }

    /// Fetch the model, unasked, where it is missing and could be used:
    /// as the microphone is turned on, and with the model it listens with.
    /// Small ([`MODEL`]'s size), from where that one comes, and checked
    /// against its size and checksum as it lands. One that failed is not
    /// fetched again until Clew is opened again.
    pub(crate) fn fetch_turn_model(&mut self) -> Task<Message> {
        if self.voice.turn.judges.is_none()
            || self.voice.turn.download.is_some()
            || self.voice.turn.error.is_some()
        {
            return Task::none();
        }
        let Some(store) = self.voice.store.clone() else {
            return Task::none();
        };
        if smart::installed(&store) {
            return Task::none();
        }
        // Another window fetching it: it is on its way.
        let Ok(claim) = Claim::take(smart::path(&store), ClaimedFor::Download) else {
            return Task::none();
        };
        self.voice.turn.error = None;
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
                    let result = (|| {
                        let mut install = smart::begin(&store).map_err(|e| {
                            tr!("could not save the model: {error}", error = e).to_string()
                        })?;
                        // How far it is is shown nowhere.
                        let mut progress = |_done: u64, _total: Option<u64>| {};
                        match fetch(
                            &MODEL.url(),
                            MODEL.bytes,
                            &worker_cancel,
                            &mut install,
                            &mut progress,
                        ) {
                            // Cancelled as it ended: not put in place — the
                            // model may be being removed by now.
                            Ok(_) if worker_cancel.load(Ordering::Relaxed) => {
                                Err(clew_core::llm::CANCELLED.to_string())
                            }
                            Ok(_) => install.finish().map(|_| ()),
                            Err(e) => Err(crate::app::voice::download_failure_sized(
                                &e,
                                install.written(),
                                MODEL.size_mb(),
                            )),
                        }
                    })();
                    let _ = tx.send(Message::Voice(VoiceMsg::TurnDownloaded(result)));
                });
                while let Some(message) = rx.recv().await {
                    let done = matches!(message, Message::Voice(VoiceMsg::TurnDownloaded(..)));
                    if output.send(message).await.is_err() || done {
                        break;
                    }
                }
            }
        });
        let (task, handle) = Task::run(stream, |m| m).abortable();
        self.voice.turn.download = Some(ModelDownload {
            done: 0,
            total: Some(MODEL.bytes),
            cancel,
            _claim: claim,
            _task: handle.abort_on_drop(),
        });
        task
    }
}
