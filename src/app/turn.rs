//! When a speaker has finished: Smart Turn ([`clew_voice::turn`]) judges
//! each pause while listening.
//!
//! Without it, listening ends after a fixed pause ([`END_SILENCE`]): long
//! enough not to cut most people off mid-thought, and so a wait after every
//! short command. With it, a short pause ([`JUDGE_AFTER`]) is judged, and
//! how long the pause is then waited out depends on what the model heard
//! ([`wait_for`]): a turn that sounds finished ends sooner — the surer the
//! model, the sooner, though never before [`SOONEST`] — and one that does
//! not is waited for up to [`HOLD_FOR`]. Whatever goes wrong with the model
//! — not downloaded, `clew-speak` missing, an answer too slow or none —
//! listening ends as it would without it.
//!
//! A verdict does not end listening by itself. It did, the moment the
//! model was more sure than not, a third of a second into the pause: a
//! breath between two halves of a sentence ended it, the first half was
//! sent as the question, and — listening for one thing said — the
//! microphone closed on the rest.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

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
/// end sooner than it would without it — and, less sure than this, for it
/// to be waited for ([`HOLD_FOR`]).
pub(crate) const DONE: f32 = 0.5;
/// How sure it must be for the pause to end soonest ([`SOONEST`]).
pub(crate) const SURE: f32 = 0.9;
/// The shortest pause that ends listening, however sure the model is.
/// People pause this long between two halves of a sentence, the first of
/// which sounds whole — "center the view … on parse_config" — and a pause
/// ended there costs a question asked of half a sentence; one waited out
/// costs half a second.
pub(crate) const SOONEST: f32 = 0.8;

/// How long a pause is waited out before it ends listening, given how
/// likely the model found it — `p`, 0 to 1 — that the speaker is done:
/// [`END_SILENCE`] with no verdict, as without the model; [`HOLD_FOR`] for
/// a turn that sounds unfinished; and for one that sounds finished, from
/// [`END_SILENCE`] at [`DONE`] down to [`SOONEST`] at [`SURE`] and over.
pub(crate) fn wait_for(p: Option<f32>) -> f32 {
    match p {
        None => END_SILENCE,
        Some(p) if p < DONE => HOLD_FOR,
        Some(p) => {
            let sure = ((p - DONE) / (SURE - DONE)).clamp(0.0, 1.0);
            END_SILENCE + (SOONEST - END_SILENCE) * sure
        }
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
    /// Let the model go.
    fn stop(&self);
}

impl Judging for Judges {
    fn warm(&self, file: &Path) -> Result<(), String> {
        Judges::warm(self, file)
    }
    fn judge(&self, file: &Path, samples: &[f32]) -> Result<f32, String> {
        Judges::judge(self, file, samples)
    }
    fn stop(&self) {
        Judges::stop(self);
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
    /// The last download's or removal's failure.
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
        // What went wrong in this listening is shown under the model in
        // Settings — until it next answers — and the pause is waited out as
        // without it. An earlier listening's is over and done with.
        let this_listening = self.voice.turn.pause.listen == listen;
        let p = match result {
            Ok(p) => {
                self.voice.turn.error = None;
                Some(p)
            }
            Err(e) => {
                if this_listening {
                    self.voice.turn.error = Some(e);
                }
                None
            }
        };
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

    /// What Smart Turn's settings messages do.
    pub(crate) fn on_turn_settings(&mut self, msg: VoiceMsg) -> Task<Message> {
        match msg {
            VoiceMsg::DownloadTurn => self.start_turn_download(),
            VoiceMsg::CancelTurnDownload => {
                if let Some(d) = self.voice.turn.download.take() {
                    d.cancel.store(true, Ordering::Relaxed);
                }
                Task::none()
            }
            VoiceMsg::TurnDownloadProgress { done, total } => {
                if let Some(d) = self.voice.turn.download.as_mut() {
                    d.done = done;
                    d.total = total;
                }
                Task::none()
            }
            VoiceMsg::TurnDownloaded(result) => {
                if self.voice.turn.download.take().is_none() {
                    return Task::none();
                }
                match result {
                    Ok(()) => {
                        self.voice.turn.error = None;
                        self.status = tr!(
                            "{model} is ready. Clew can now tell when you have finished speaking.",
                            model = MODEL.name
                        );
                    }
                    Err(e) => {
                        self.status = tr!(
                            "Could not download {model}: {error}",
                            model = MODEL.name,
                            error = e
                        );
                        self.voice.turn.error = Some(e);
                    }
                }
                Task::none()
            }
            VoiceMsg::RemoveTurn => self.remove_turn_model(),
            VoiceMsg::TurnRemoved(result) => {
                match result {
                    Ok(()) => {
                        self.voice.turn.error = None;
                        self.status = tr!("Removed {model}", model = MODEL.name);
                    }
                    Err(e) => {
                        self.status = tr!(
                            "Could not remove {model}: {error}",
                            model = MODEL.name,
                            error = e
                        );
                        self.voice.turn.error = Some(e);
                    }
                }
                Task::none()
            }
            _ => Task::none(),
        }
    }

    /// Download the model (the user's go-ahead: the button that says its
    /// size), checked against its size and checksum as it lands.
    fn start_turn_download(&mut self) -> Task<Message> {
        if self.voice.turn.download.is_some() {
            return Task::none();
        }
        let Some(store) = self.voice.store.clone() else {
            self.status = tr!("There's no data directory to store the model in").into();
            return Task::none();
        };
        let claim = match Claim::take(smart::path(&store), ClaimedFor::Download) {
            Ok(claim) => claim,
            Err(held) => {
                self.status = held.busy(MODEL.name);
                return Task::none();
            }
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
                        let mut last = Instant::now();
                        let mut progress = |done: u64, total: Option<u64>| {
                            if last.elapsed() >= Duration::from_millis(150) {
                                last = Instant::now();
                                let _ = tx.send(Message::Voice(VoiceMsg::TurnDownloadProgress {
                                    done,
                                    total,
                                }));
                            }
                        };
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
        self.status = tr!(
            "Downloading {model} ({size} MB)…",
            model = MODEL.name,
            size = MODEL.size_mb()
        );
        task
    }

    /// Remove the model: what runs it lets go first — Windows will not
    /// delete a file in use — and nothing downloads it meanwhile.
    fn remove_turn_model(&mut self) -> Task<Message> {
        let Some(store) = self.voice.store.clone() else {
            return Task::none();
        };
        let claim = match Claim::take(smart::path(&store), ClaimedFor::Removal) {
            Ok(claim) => claim,
            Err(held) => {
                self.status = held.busy(MODEL.name);
                return Task::none();
            }
        };
        let judges = self.voice.turn.judges.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let _claim = claim;
                    if let Some(judges) = judges {
                        judges.stop();
                    }
                    smart::remove(&store).map_err(|e| e.to_string())
                })
                .await
                .unwrap_or_else(|_| Err(tr!("the removal failed unexpectedly").into()))
            },
            |result| Message::Voice(VoiceMsg::TurnRemoved(result)),
        )
    }
}
