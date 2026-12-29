//! The multi-window shell.
//!
//! clew runs under an iced daemon: this layer holds one independent [`App`] per
//! window and routes each window's messages back to *its own* `App`. The trick
//! is `map`: a window's view maps its `Message`s to `Shell::Window(id, _)`, so a
//! click and the async Tasks it spawns always return to the window that produced
//! them. Global input events carry the originating window id from `listen_with`;
//! the app-global menu bar targets the focused window via `Shell::ToFocused`,
//! except for the two commands that are the shell's own: New Window and Quit.
//!
//! A window goes only through [`Clew::close_window`], which runs its teardown,
//! and clew exits only once no window is left and no teardown is still running
//! ([`Clew::exit_if_done`]). The work a window owns is not all held by its
//! `App` — a debug adapter and its debuggee belong to a stream on the daemon's
//! runtime, and the only thing that stops them is a teardown that runs
//! *before* the process goes away. That includes the quit an update install
//! asks for: it is [`Shell::Quit`], every window's teardown, not just the
//! installing window's. It includes the quit macOS asks for too — the Dock's
//! Quit item, a log-out — which AppKit hands over as [`Shell::Terminate`] (see
//! `crate::macos::terminate`). What that CANNOT cover is a process death clew
//! is not asked about: Force Quit, a signal, or a crash, and there the adapter
//! is still on its own.
//!
//! Nothing is torn down before it is asked about. A window asked to close
//! sends the bookmark, note and walkthrough edits its journal holds, and
//! closes once its host has confirmed all of them — sent is not saved over a
//! link that died without anyone noticing. What it would leave unsaved once
//! the host has answered, or the grace is over — edits no transport took,
//! edits the host has not confirmed, edits the host could not save, edits
//! that wait for an earlier one to be saved, and the ones given up since it
//! began to close — is asked about in one question, in a sheet on the window
//! ([`Shell::CloseRequested`]); kept open, the window goes on sending them. A
//! quit sends and waits the same way for every window, and asks once, for
//! all of them, before any window's teardown. Once the user has agreed,
//! teardown and exit follow at once: no exit waits on a question, and no
//! window stays usable after its teardown.
//!
//! A question is asked where the user sees it — its window brought forward,
//! and clew with it when the user asked for the close in clew or macOS waits
//! on the answer ([`Asker`]) — and its sheet ends the sheets on the window
//! first, so it never waits behind one. A question that no longer stands —
//! its window closing, a quit taking its place, its edits saved after all —
//! is withdrawn, and a sheet not begun by then never is. No window is closed
//! with a sheet on it: its sheets are ended first — clew's questions, and
//! the file pickers, which are sheets on the window they were opened from.
//!
//! Key presses a focused widget already consumed (a character typed into a text
//! field, ⌥← moving its caret) are NOT forwarded to the window's key handler —
//! see [`forward_key`] — so typing never drives the reading motions behind it.
//!
//! The keymap is global (one `[keymap]` in config.toml) while every window holds
//! its own copy. When one window's copy changes, the shell hands it to the other
//! windows and rebuilds the menu bar from it, so every window and the menu fire
//! on the same chords.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iced::futures::FutureExt;
use iced::futures::future::BoxFuture;
use iced::{Element, Size, Subscription, Task, Theme, keyboard, window};

use crate::app::UnsavedEdits;
use crate::app::beside::Spot;
use crate::app::voice::Listening;
use crate::tr_noop;
use crate::{App, Message};
use crate::{EditorMsg, ProjectMsg, SettingsMsg, TutorialMsg, UpdaterMsg, WindowMsg};

/// The daemon's top-level state: one `App` per open window.
pub struct Clew {
    windows: HashMap<window::Id, App>,
    /// The window that most recently gained focus — the target of the app-global
    /// menu bar and any "current window" action.
    focused: Option<window::Id>,
    /// The windows asked to close and not closed yet: where each close
    /// stands — its edits sent and its host's answers awaited, or its
    /// question on screen — and who asked for it.
    closing: HashMap<window::Id, Close>,
    /// A quit under way, and where it stands: every window's edits sent and
    /// their hosts' answers awaited, or its question on screen.
    quitting: Option<Pending>,
    /// The windows asked to close while a quit went on for every window —
    /// waiting on the hosts, or asking on the window asked to close — and
    /// the closes the quit took over as it began, and who asked: they close
    /// with the rest when it goes ahead, and as asked when it is cancelled.
    held_closes: HashMap<window::Id, Asker>,
    /// macOS asked to terminate ([`Shell::Terminate`]) and waits for the
    /// answer.
    terminating: bool,
    /// The teardowns still running, by ticket ([`Clew::track`]): the exit
    /// waits for them.
    tearing_down: HashSet<u64>,
    /// The exit has been issued (or left to AppKit).
    exiting: bool,
    /// Clew starts again as it exits, presenting its windows directly: iced
    /// draws in software a window made for a visual, which shows none of it
    /// ([`Platform::presents_through_visual`]).
    relaunch: bool,
    /// The last ticket handed out, to a question, a wait or a teardown.
    tickets: u64,
    /// The windows opened for a folder ([`Clew::place_folder`]), and which,
    /// until it is open in them: one whose folder is refused at its first
    /// open has nothing else to be there for, and goes.
    born_for: HashMap<window::Id, PathBuf>,
    /// What the shell leaves to the platform.
    platform: Box<dyn Platform>,
}

/// Who asked for a close, or a quit — which says how far its question may
/// go to be seen ([`Platform::present`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asker {
    /// The user, in clew — its close control, ⌘W, ⌘Q, an update's install:
    /// clew comes forward for the question, even from behind an app the user
    /// went to while the close waited on the host.
    User,
    /// Something outside clew closed the window — a window manager, a
    /// script: clew comes forward only when it is in front already, and
    /// otherwise its Dock icon only asks for attention, once.
    Outside,
    /// macOS — the Dock's Quit, a log-out, a restart — which waits on the
    /// answer: clew comes forward, and its Dock icon asks for attention
    /// until it has.
    System,
}

/// A close under way.
struct Close {
    /// Where it stands.
    pending: Pending,
    /// Who asked for it.
    by: Asker,
}

/// Where a close, or a quit, stands before it goes ahead.
enum Pending {
    /// The journals were sent ([`App::flush_remote_edits`]), and it waits
    /// for the hosts' answers to all they sent but `agreed`, the edits the
    /// user agreed to lose — and to an agreed one that an edit made since
    /// waits behind (`App::awaits_host`) — until the grace `ticket` names is
    /// over ([`Shell::Waited`]).
    Confirming {
        ticket: u64,
        agreed: HashSet<String>,
    },
    /// Its question is on screen, in a sheet on window `on`.
    Asking { on: window::Id, asked: Asked },
}

impl Pending {
    /// Whether this is question `ticket`, on screen.
    fn asks(&self, ticket: u64) -> bool {
        matches!(self, Pending::Asking { asked, .. } if asked.ticket == ticket)
    }

    /// Whether this waits on the hosts until the grace `ticket` names is
    /// over.
    fn waits(&self, ticket: u64) -> bool {
        matches!(self, Pending::Confirming { ticket: t, .. } if *t == ticket)
    }
}

/// A question on screen.
struct Asked {
    /// What its answer comes back under ([`Shell::Answered`]).
    ticket: u64,
    /// The edits the user agreed to lose before it was asked, by id.
    agreed: HashSet<String>,
    /// The edits it names, by id.
    named: HashSet<String>,
    /// Set once it no longer stands — its window closing, a quit taking its
    /// place, its edits saved after all: its window is not brought forward
    /// for it, and its sheet, not begun by then, never is ([`Platform::ask`]).
    /// Its answer is not wanted then — but for a question whose edits were
    /// saved ([`Self::ending`]), where the answer that ends its sheet
    /// decides.
    withdrawn: Arc<AtomicBool>,
    /// Its edits were saved while it was up, and its sheet is being ended:
    /// the answer that ends it decides ([`Clew::answered`]) — the user's,
    /// when they answered first, and otherwise the close, or the quit,
    /// goes on.
    ending: bool,
}

impl Asked {
    fn new(ticket: u64, lost: &[UnsavedEdits], agreed: HashSet<String>) -> Asked {
        Asked {
            ticket,
            agreed,
            named: lost.iter().flat_map(|l| l.ids.iter().cloned()).collect(),
            withdrawn: Arc::default(),
            ending: false,
        }
    }

    /// Every edit the user agrees to lose by answering it so: the ones it
    /// names, and the ones agreed to before it was asked.
    fn lost(&self) -> HashSet<String> {
        self.agreed.union(&self.named).cloned().collect()
    }

    /// It no longer stands.
    fn withdraw(&self) {
        self.withdrawn.store(true, Ordering::SeqCst);
    }
}

/// Whether `agreed` holds every edit `lost` names: none of them is lost
/// without the user having agreed.
fn covered(agreed: &HashSet<String>, lost: &[UnsavedEdits]) -> bool {
    lost.iter()
        .flat_map(|l| &l.ids)
        .all(|id| agreed.contains(id))
}

/// Whether `app` holds nothing it would leave unsaved beyond `agreed`.
fn saved(app: &App, agreed: &HashSet<String>) -> bool {
    app.unsaved_edits()
        .is_none_or(|lost| covered(agreed, std::slice::from_ref(&lost)))
}

/// A question the shell asks before edits are lost that cannot be sent,
/// that their host has not confirmed or could not save, that wait for an
/// earlier one to be saved, or that were given up: shown in a sheet on a
/// window, with two buttons.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Question {
    title: String,
    message: String,
    /// The default button, which keeps the edits: the window, or clew, stays
    /// open.
    keep: &'static str,
    /// The other, which gives them up.
    lose: &'static str,
}

/// The buttons of a window's question, in English: a [`Question`] carries
/// them in the reader's language (`crate::i18n::lookup`).
const KEEP_WINDOW: &str = tr_noop!("Keep Window Open");
const CLOSE_ANYWAY: &str = tr_noop!("Close Anyway");
/// The buttons of a quit's question.
const CANCEL_QUIT: &str = tr_noop!("Cancel");
const QUIT_ANYWAY: &str = tr_noop!("Quit Anyway");

/// How a question's sheet ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// The user chose to keep the edits: the default button.
    Keep,
    /// The user chose to lose them.
    Lose,
    /// No button did: clew ended the sheet, or never began it — a question
    /// withdrawn, a window gone before its sheet could show. (Off macOS,
    /// where a dialog is not a sheet clew can end, the window manager's
    /// close.)
    Ended,
}

/// What the shell leaves to the platform: showing its questions, waiting on
/// the clew-servers, and answering macOS. Injected, so a test's `update`
/// never shows a sheet, waits on another test's servers, or talks to AppKit.
trait Platform {
    /// Bring `window` where the user sees it before a question is asked on
    /// it — as far as `asker` allows — unless the question is `withdrawn`
    /// by then.
    fn present(&self, window: window::Id, asker: Asker, withdrawn: Arc<AtomicBool>) -> Task<()>;
    /// Ask `question` in a sheet on `window`, ending the sheets on it first
    /// — a file picker's, a question it takes the place of — so it is never
    /// queued behind one: how its sheet ended ([`Answer`]) — by the user's
    /// button, or by clew, which also answers for a window gone before its
    /// sheet could show, and for a question `withdrawn` by then, whose sheet
    /// is never begun.
    fn ask(
        &self,
        window: window::Id,
        question: Question,
        withdrawn: Arc<AtomicBool>,
    ) -> Task<Answer>;
    /// End the sheets on `window`, each answering [`Answer::Ended`]: before
    /// it closes, and when the question they show no longer stands.
    fn dismiss(&self, window: window::Id) -> Task<()>;
    /// Where a window opened beside `front` goes, and how large
    /// (`crate::app::beside`) — `front` being `size` inside: `None` where
    /// the window system says nothing of where a window is (Wayland, which
    /// places windows itself). Nothing at all for a window iced no longer
    /// has, or has not opened yet.
    fn beside(&self, front: window::Id, size: Size) -> Task<Option<Spot>>;
    /// Resolves once every clew-server this process spawned has been reaped.
    fn servers_reaped(&self) -> BoxFuture<'static, ()>;
    /// How long an exit waits for one teardown at most — and a close, or a
    /// quit, for the hosts to confirm the edits it sent.
    fn grace(&self) -> Duration;
    /// Answer macOS's request to terminate ([`Shell::Terminate`]): `true`
    /// lets it terminate the process, `false` keeps clew running.
    fn reply_terminate(&self, terminate: bool);
    /// Whether clew's windows present through a DirectComposition visual
    /// (`app::corners`), which shows nothing iced draws in software.
    fn presents_through_visual(&self) -> bool;
    /// Start clew again as it was started, presenting its windows directly
    /// (`app::corners`): as it exits, having found a window it made for a
    /// visual drawn in software.
    fn relaunch_presenting_directly(&self);
}

/// The platform clew runs on: questions in native sheets (rfd, an `NSAlert`
/// on macOS), and AppKit's terminate request answered to AppKit.
struct Native;

impl Platform for Native {
    fn present(&self, window: window::Id, asker: Asker, withdrawn: Arc<AtomicBool>) -> Task<()> {
        bring_forward(window, asker, withdrawn)
    }

    fn ask(
        &self,
        window: window::Id,
        question: Question,
        withdrawn: Arc<AtomicBool>,
    ) -> Task<Answer> {
        sheet(window, question, withdrawn)
    }

    fn dismiss(&self, window: window::Id) -> Task<()> {
        end_sheets(window)
    }

    fn beside(&self, front: window::Id, size: Size) -> Task<Option<Spot>> {
        let least = crate::window_settings().min_size.unwrap_or(Size::ZERO);
        // On macOS from the window itself, which knows its screen: what of
        // it is clear of the menu bar and the Dock, and which screen it is.
        #[cfg(target_os = "macos")]
        {
            let _ = size;
            iced::window::run(front, move |front| {
                crate::macos::window::beside(front, least)
            })
        }
        // Elsewhere iced says where the window is, and nothing of its
        // screen: a step from it, wherever that falls.
        #[cfg(not(target_os = "macos"))]
        {
            iced::window::position(front).map(move |at| {
                at.map(|at| crate::app::beside::beside(iced::Rectangle::new(at, size), None, least))
            })
        }
    }

    fn servers_reaped(&self) -> BoxFuture<'static, ()> {
        crate::server::all_servers_reaped().boxed()
    }

    fn grace(&self) -> Duration {
        TEARDOWN_GRACE
    }

    fn reply_terminate(&self, terminate: bool) {
        #[cfg(target_os = "macos")]
        crate::macos::terminate::reply(terminate);
        #[cfg(not(target_os = "macos"))]
        let _ = terminate;
    }

    fn presents_through_visual(&self) -> bool {
        crate::app::corners::through_visual()
    }

    fn relaunch_presenting_directly(&self) {
        #[cfg(windows)]
        crate::app::corners::relaunch_presenting_directly();
    }
}

/// Bring `window` where the user sees it, from its own callback, on the main
/// thread (see `crate::macos::window::bring_forward`) — unless the question
/// is `withdrawn` by then.
#[cfg(target_os = "macos")]
fn bring_forward(window: window::Id, asker: Asker, withdrawn: Arc<AtomicBool>) -> Task<()> {
    // Whether clew comes forward from behind the app the user is in, and
    // whether its Dock icon asks for attention until it has, or once.
    let (activate, critical) = match asker {
        Asker::User => (true, false),
        Asker::Outside => (false, false),
        Asker::System => (true, true),
    };
    iced::window::run(window, move |window| {
        if !withdrawn.load(Ordering::SeqCst) {
            crate::macos::window::bring_forward(window, activate, critical);
        }
    })
}

/// Bring `window` where the user sees it, as far as iced can say so.
#[cfg(not(target_os = "macos"))]
fn bring_forward(window: window::Id, asker: Asker, withdrawn: Arc<AtomicBool>) -> Task<()> {
    // iced's window operations cannot look at the question as they run.
    let _ = withdrawn;
    let restore = iced::window::minimize(window, false);
    if asker == Asker::Outside {
        return restore;
    }
    Task::batch([restore, iced::window::gain_focus(window)])
}

/// End the sheets on `window`, from its own callback, on the main thread
/// (see `crate::macos::window::end_sheets`).
#[cfg(target_os = "macos")]
fn end_sheets(window: window::Id) -> Task<()> {
    iced::window::run(window, |window| crate::macos::window::end_sheets(window))
}

/// End the sheets on `window`: rfd's dialogs elsewhere cannot be ended from
/// here.
#[cfg(not(target_os = "macos"))]
fn end_sheets(window: window::Id) -> Task<()> {
    let _ = window;
    Task::none()
}

/// `question` in a sheet on `window`, answering how the sheet ended.
///
/// Window-modal, so the question stays with the window it is about, and it
/// is shown from the window's own callback, on the main thread, which is
/// where AppKit wants its sheets begun — after the sheets on the window are
/// ended, in the same callback, so nothing is begun between. A window that
/// closed before the callback ran gets none: the callback is dropped and
/// its channel with it, which answers [`Answer::Ended`]. So does a question
/// withdrawn by then: a quit took its place, or its window is closing, and
/// its sheet would have been queued behind the one that replaced it.
///
/// A button answers as itself. A sheet clew ends (`end_sheets`, which ends
/// it with `NSModalResponseAbort`) is one no button ended, which rfd reads
/// as `Cancel` — neither button's — and answers [`Answer::Ended`]: so a
/// click that came first is told from the end clew asked for after it.
fn sheet(window: window::Id, question: Question, withdrawn: Arc<AtomicBool>) -> Task<Answer> {
    let Question {
        title,
        message,
        keep,
        lose,
    } = question;
    iced::window::run(window, move |parent| {
        if withdrawn.load(Ordering::SeqCst) {
            return None;
        }
        #[cfg(target_os = "macos")]
        crate::macos::window::end_sheets(parent);
        Some(
            rfd::AsyncMessageDialog::new()
                .set_level(rfd::MessageLevel::Warning)
                .set_title(title)
                .set_description(message)
                // The first button is the default (Return), so `keep` is.
                .set_buttons(rfd::MessageButtons::OkCancelCustom(
                    keep.into(),
                    lose.into(),
                ))
                .set_parent(parent)
                .show(),
        )
    })
    .collect()
    .then(move |shown| match shown.into_iter().flatten().next() {
        Some(answer) => Task::future(answer).map(move |answer| match answer {
            rfd::MessageDialogResult::Custom(button) if button == lose => Answer::Lose,
            rfd::MessageDialogResult::Custom(button) if button == keep => Answer::Keep,
            _ => Answer::Ended,
        }),
        None => Task::done(Answer::Ended),
    })
}

/// The daemon's message: window-scoped app messages plus window lifecycle.
#[derive(Debug, Clone)]
pub enum Shell {
    /// Deliver an app message to a specific window's `App`.
    Window(window::Id, Message),
    /// Deliver an app message to the focused window (from the app-global menu).
    #[cfg_attr(
        all(not(target_os = "macos"), not(test)),
        expect(dead_code, reason = "sent by macOS's menu bar and appearance watch")
    )]
    ToFocused(Message),
    /// Open a new, independent window.
    #[cfg_attr(
        all(not(target_os = "macos"), not(test)),
        expect(dead_code, reason = "sent by macOS's menu bar")
    )]
    NewWindow,
    /// A window finished opening, at this size — set up its native chrome
    /// (main thread).
    Opened(window::Id, iced::Size),
    /// The OS asked a window to close — a window manager, a script. It
    /// goes once its host has confirmed the edits it sends as it goes, and
    /// what it would leave unsaved is asked about first — as when clew's
    /// own close control or ⌘W asks (`WindowMsg::Close`).
    CloseRequested(window::Id),
    /// A window closed. Normally one [`Clew::close_window`] tore down as it
    /// closed it; one that closed any other way is torn down now.
    Closed(window::Id),
    /// Quit the app: every window sends its edits and waits for its host,
    /// what they would leave unsaved is asked about, and then every window
    /// is torn down and clew exits.
    Quit,
    /// macOS asked the app to terminate — the Dock's Quit item, a log-out, a
    /// restart — and waits for the answer: a [`Shell::Quit`] whose outcome
    /// AppKit is told.
    #[cfg_attr(
        all(not(target_os = "macos"), not(test)),
        expect(dead_code, reason = "sent by macOS's terminate request")
    )]
    Terminate,
    /// Question `ticket`'s sheet ended, as `answer` says: the user chose to
    /// keep the edits it was about, or to lose them, or clew ended it.
    Answered { ticket: u64, answer: Answer },
    /// The close or quit waiting under `ticket` has waited its grace for the
    /// hosts to confirm what it sent.
    Waited(u64),
    /// The teardown `ticket` finished, or its grace ran out.
    TornDown(u64),
}

/// How long a quit waits for the windows' teardown before exiting regardless
/// — and a close, or a quit, for the hosts to confirm the edits it sent.
///
/// The teardown's own bound is the DAP client's 60 s request timeout, which is a
/// reasonable wait for a live adapter and a terrible one for ⌘Q: an adapter that
/// has stopped answering would hold the whole app open. Long enough for a
/// `disconnect` round trip on a working adapter, short enough that a wedged one
/// is not felt. The same holds for a host's answer to an edit: a working link
/// answers in far less, and a dead one is asked about rather than waited on.
const TEARDOWN_GRACE: Duration = Duration::from_secs(2);

/// Open the first window and seed its `App`.
pub fn boot() -> (Clew, Task<Shell>) {
    let mut clew = Clew::new(Box::new(Native));
    // Downloads abandoned by a clew that died mid-stream are nobody's to clean
    // up at runtime, and the data root they now live in is never swept by the
    // OS. Off-thread: it can be removing a disk image, and nothing waits on it.
    std::thread::spawn(crate::updater::sweep_stale_downloads);
    // The first window opens what clew was started with; New Window opens
    // empty.
    let task = clew.open_window(true, None);
    // Clew's windows are never one window's tabs: macOS, told in System
    // Settings to prefer tabs, made every new window a tab of the first —
    // in a tab bar that sits in the title bar these windows hide — and put
    // its tab commands in the Window menu.
    let untabbed = iced::window::allow_automatic_tabbing(false);
    (clew, Task::batch([task, untabbed]))
}

impl Clew {
    /// No window yet, on `platform`.
    fn new(platform: Box<dyn Platform>) -> Clew {
        Clew {
            windows: HashMap::new(),
            focused: None,
            closing: HashMap::new(),
            quitting: None,
            held_closes: HashMap::new(),
            terminating: false,
            tearing_down: HashSet::new(),
            exiting: false,
            relaunch: false,
            tickets: 0,
            born_for: HashMap::new(),
            platform,
        }
    }

    /// A ticket not handed out before.
    fn ticket(&mut self) -> u64 {
        self.tickets += 1;
        self.tickets
    }

    /// Open a new window with a fresh `App`. `restore` opens what clew was
    /// started with (the first window, at launch); otherwise the window
    /// starts empty, ready for the user to open a folder — the standard
    /// "New Window" — or with `first` already told to it: the folder it is
    /// opened for, so it is never drawn without it.
    ///
    /// It opens a step from the window in front ([`Platform::beside`]),
    /// which every window opened exactly over, at the same size — nothing
    /// but what was in it said a window had opened.
    fn open_window(&mut self, restore: bool, first: Option<Message>) -> Task<Shell> {
        self.open(restore, first).1
    }

    /// [`Clew::open_window`], and which window it opened.
    fn open(&mut self, restore: bool, first: Option<Message>) -> (window::Id, Task<Shell>) {
        // The window it opens beside: the one in front, as far as the shell
        // knows — one that fills its screen has no room beside it, and the
        // new one opens in the middle, at its own size.
        let front = self
            .focused
            .filter(|front| self.windows.contains_key(front))
            .or_else(|| self.windows.keys().next().copied());
        let beside = front
            .and_then(|front| self.windows.get(&front).map(|app| (front, app)))
            .filter(|(_, app)| !app.fullscreen && !app.maximized)
            .map(|(front, app)| (front, Size::new(app.window_width, app.window_height)));
        // What the windows already open run on: the keymap and the voice
        // settings. Building an `App` loads both from `config.toml`, so a
        // later window fired other chords than they did after a binding's
        // save failed, and went back to what the file said for a voice
        // setting whose save failed — and its next voice change carried that
        // to every window. It joins them instead. (The appearance it joins
        // by itself: `theme::init` applies the saved one once, for the first
        // window.) And what else is chosen for every window
        // (`App::shared`), and the folders opened before: read from its
        // file only at launch, so a new window's welcome screen offered
        // none of them.
        let live = front.and_then(|front| self.windows.get(&front)).map(|app| {
            (
                app.keymap.clone(),
                app.voice.prefs.clone(),
                app.shared(),
                app.recent_folders.clone(),
            )
        });
        let (mut app, init) = if restore {
            App::new()
        } else {
            (App::blank(), Task::none())
        };
        if let Some((keymap, voice, shared, recent)) = live {
            app.keymap = keymap;
            app.voice.prefs = voice;
            app.join(shared);
            app.recent_folders = recent;
        }
        let id = window::Id::unique();
        // The App targets window operations (close / minimize / fullscreen) at
        // its own window.
        app.main_window = Some(id);
        let first = match first {
            Some(first) => app.update(first),
            None => Task::none(),
        };
        self.windows.insert(id, app);
        self.focused = Some(id);
        // Called by its name: the window in front waits for it.
        wait_in_front(self, id, None);
        let open = match beside {
            // Where it goes is the window in front's to say first. Whatever
            // comes of asking — a spot, none, or no answer at all, for a
            // window iced does not have — the window opens: one with an
            // `App` and nothing on screen would keep clew running unseen
            // once every other window had closed.
            Some((front, size)) => {
                let spot = Arc::new(Mutex::new(None));
                let found = spot.clone();
                self.platform
                    .beside(front, size)
                    .map(move |at| {
                        *found.lock().unwrap_or_else(|e| e.into_inner()) = at;
                    })
                    .discard()
                    .chain(Task::done(()).then(move |()| {
                        open_at(id, *spot.lock().unwrap_or_else(|e| e.into_inner()))
                    }))
            }
            None => open_at(id, None),
        };
        let task = Task::batch([
            init.map(move |m| Shell::Window(id, m)),
            first.map(move |m| Shell::Window(id, m)),
            // The window actually opens when this Task runs; its id output is
            // unused (chrome setup happens on the Window::Opened event instead).
            open.map(move |_| Shell::Window(id, Message::Noop)),
        ]);
        (id, task)
    }

    /// Where a folder picked in window `id` opens, when that is not `id`
    /// itself — `None` leaves it to the window, as before there was more
    /// than one.
    ///
    /// One folder, one window. A folder open already — or being opened: the
    /// question of its first open on screen, its files being read — is not
    /// opened a second time: its window comes forward. Two windows on one
    /// folder each kept the reading trail, the place in each file and the
    /// explanations' cache in the same files under its `.clew`, the last to
    /// write winning. And a window with a folder open keeps it: another
    /// folder opens in a window of its own, beside it, where it used to take
    /// the first one's place — everything running for that one stopped, and
    /// its place on screen gone — for want of a second window. (Close Folder
    /// empties a window for the next one.) So does a folder of this machine
    /// picked in a window that is on another host, where the pick went
    /// nowhere.
    ///
    /// `instead` is a folder asked for in the place of the one open in `id`
    /// (`ProjectMsg::OpenInstead`): it comes forward where it is open
    /// already, and is otherwise `id`'s to open, never another window's.
    fn place_folder(&mut self, id: window::Id, root: &Path, instead: bool) -> Option<Task<Shell>> {
        let app = self.windows.get(&id)?;
        // A folder on another host is that window's own business: nothing
        // here can look at it.
        if instead && app.connection.is_remote() {
            return None;
        }
        // Not there: the window says so, and takes it off its list.
        if !root.is_dir() {
            return None;
        }
        let real = root.canonicalize().ok();
        let real = real.as_deref();
        // Its own, picked again: read again here, as it was.
        if app.holds_folder(root, real) {
            return None;
        }
        // The pick is taken from the window it was made in: told so, it
        // puts away the menu the pick came from.
        let taken = Task::done(Shell::Window(
            id,
            Message::Project(ProjectMsg::FolderPicked(None)),
        ));
        let elsewhere = self
            .windows
            .iter()
            .find(|(_, other)| other.holds_folder(root, real))
            .map(|(other, _)| *other);
        if let Some(other) = elsewhere {
            let forward = self
                .platform
                .present(other, Asker::User, Arc::new(AtomicBool::new(false)))
                .discard();
            return Some(Task::batch([taken, forward]));
        }
        if instead || (app.proj.project.is_none() && !app.connection.is_remote()) {
            return None;
        }
        let pick = Message::Project(ProjectMsg::FolderPicked(Some(root.to_path_buf())));
        let (born, opened) = self.open(false, Some(pick));
        self.born_for.insert(born, root.to_path_buf());
        Some(Task::batch([taken, opened]))
    }

    /// Window `id` was asked to close, by `by`: it goes once its host has
    /// confirmed what it sends as it goes, and what it would leave unsaved
    /// is asked about first ([`Clew::send_then_close`]).
    fn request_close(&mut self, id: window::Id, by: Asker) -> Task<Shell> {
        if !self.windows.contains_key(&id) {
            return Task::none();
        }
        // A quit that waits on every window's host, or asks on this one,
        // closes it with the rest. The close is kept, not dropped: if the
        // quit is cancelled, the window closes as asked here.
        let quit_holds = match &self.quitting {
            Some(Pending::Confirming { .. }) => true,
            Some(Pending::Asking { on, .. }) => *on == id,
            None => false,
        };
        if quit_holds {
            self.held_closes.entry(id).or_insert(by);
            return Task::none();
        }
        // Its close is under way already — waiting on its host, which its
        // status line says, or asking: it goes on there.
        if self.closing.contains_key(&id) {
            return Task::none();
        }
        // Its own close carries the request now: held too, it was asked
        // for again once the quit was cancelled — after the user had kept
        // the window open. (A quit that goes on takes it over again:
        // `drop_closes`.)
        self.held_closes.remove(&id);
        self.send_then_close(id, by, HashSet::new())
    }

    /// Window `id` may close, losing `agreed` — the edits the user agreed
    /// to lose; none before anything was asked. It sends what its journal
    /// holds, and waits for its host's answers to all of it but `agreed` —
    /// and to an agreed edit that one made since waits behind, directly or
    /// through edits held in turn, whose answer lets that one go
    /// (`App::awaits_host`) — up to the grace ([`Clew::waited`]): sent is
    /// not saved, as a transport that died without anyone noticing takes
    /// frames into a pipe that goes nowhere, and SSH notices only after
    /// about 45 s. The window stays open and working meanwhile, and says why
    /// on its status line; nothing blocks. Then it goes on
    /// ([`Clew::decide_close`]).
    fn send_then_close(
        &mut self,
        id: window::Id,
        by: Asker,
        agreed: HashSet<String>,
    ) -> Task<Shell> {
        let Some(app) = self.windows.get_mut(&id) else {
            return Task::none();
        };
        app.flush_remote_edits();
        if !app.awaits_host(&agreed) {
            return self.decide_close(id, by, agreed);
        }
        app.show_waiting(false, &agreed);
        let ticket = self.ticket();
        let pending = Pending::Confirming { ticket, agreed };
        self.closing.insert(id, Close { pending, by });
        self.wait_grace(ticket)
    }

    /// Window `id`'s host has answered what its close sent, or the grace is
    /// over: the window closes — unless it would leave edits unsaved beyond
    /// `agreed`. Those are asked about, all of them in one question, whatever
    /// the reason: no transport took them, the host has not confirmed them,
    /// the host could not save them, they wait for an earlier one to be
    /// saved — or they were given up (`UnsavedEdits`).
    fn decide_close(&mut self, id: window::Id, by: Asker, agreed: HashSet<String>) -> Task<Shell> {
        let Some(app) = self.windows.get_mut(&id) else {
            return Task::none();
        };
        app.end_waiting();
        match app
            .unsaved_edits()
            .filter(|lost| !covered(&agreed, std::slice::from_ref(lost)))
        {
            Some(lost) => self.ask_close(id, by, lost, agreed),
            None => self.close_window(id),
        }
    }

    /// Ask, in a sheet on window `id`, whether it may close and lose `lost`
    /// — and `agreed`, the edits the user agreed to lose already.
    fn ask_close(
        &mut self,
        id: window::Id,
        by: Asker,
        lost: UnsavedEdits,
        agreed: HashSet<String>,
    ) -> Task<Shell> {
        let (title, message) = crate::app::close_question(&lost);
        let question = Question {
            title,
            message,
            keep: crate::i18n::lookup(KEEP_WINDOW),
            lose: crate::i18n::lookup(CLOSE_ANYWAY),
        };
        let asked = Asked::new(self.ticket(), std::slice::from_ref(&lost), agreed);
        let task = self.ask_on(id, question, &asked, by);
        let pending = Pending::Asking { on: id, asked };
        self.closing.insert(id, Close { pending, by });
        task
    }

    /// Ask `question` — `asked` — in a sheet on window `on`, brought where
    /// the user sees it first, as far as `by` allows. rfd only begins the
    /// sheet, and one begun on a hidden app or a minimized window was a
    /// question nobody saw: the quit waiting on it seemed to hang, and a
    /// log-out ended with macOS saying clew interrupted it.
    fn ask_on(&self, on: window::Id, question: Question, asked: &Asked, by: Asker) -> Task<Shell> {
        let ticket = asked.ticket;
        let present = self
            .platform
            .present(on, by, asked.withdrawn.clone())
            .discard();
        let ask = self
            .platform
            .ask(on, question, asked.withdrawn.clone())
            .map(move |answer| Shell::Answered { ticket, answer });
        present.chain(ask)
    }

    /// [`Shell::Waited`] under `ticket`, once the grace is over.
    fn wait_grace(&self, ticket: u64) -> Task<Shell> {
        let grace = self.platform.grace();
        // Built inside the future so no timer is armed until this runs.
        Task::future(async move { tokio::time::sleep(grace).await })
            .discard()
            .chain(Task::done(Shell::Waited(ticket)))
    }

    /// Window `id` has taken a message — maybe its host's answer, maybe an
    /// edit made while it waits.
    ///
    /// A close, or a quit, that waits on the hosts sends such an edit at
    /// once, as it sent the rest, and goes on once nothing it waits for is
    /// left unanswered. A question whose edits are all saved since it was
    /// asked no longer stands: it is withdrawn and its sheet ended, and the
    /// answer that ends the sheet decides ([`Clew::answered`]). The user may
    /// have answered first — their click and this message on their way at
    /// once — and a close decided here went on over Keep Window Open, a quit
    /// over Cancel, and macOS was told it could log out.
    fn settle(&mut self, id: window::Id) -> Task<Shell> {
        let Some(app) = self.windows.get_mut(&id) else {
            return Task::none();
        };
        if let Some(close) = self.closing.get_mut(&id) {
            let settled = match &mut close.pending {
                Pending::Confirming { agreed, .. } => {
                    app.send_closing_edits();
                    if app.awaits_host(agreed) {
                        app.update_waiting(false, agreed);
                        Some(Task::none())
                    } else {
                        None
                    }
                }
                Pending::Asking { on, asked } => {
                    if asked.ending || !saved(app, &asked.agreed) {
                        Some(Task::none())
                    } else {
                        asked.ending = true;
                        asked.withdraw();
                        Some(self.platform.dismiss(*on).discard())
                    }
                }
            };
            let settled = match settled {
                Some(task) => task,
                None => match self.closing.remove(&id) {
                    Some(Close {
                        pending: Pending::Confirming { agreed, .. },
                        by,
                    }) => self.decide_close(id, by, agreed),
                    _ => Task::none(),
                },
            };
            // Whatever became of its own close, what the window saved may
            // leave a quit's question standing over nothing: looked at
            // again. Only a close that closed its window used to
            // (`close_window`), and the question stood — a log-out waiting
            // on it.
            return Task::batch([settled, self.withdraw_quit_question_if_saved()]);
        }
        match &mut self.quitting {
            Some(Pending::Confirming { agreed, .. }) => {
                app.send_closing_edits();
                if app.awaits_host(agreed) {
                    app.update_waiting(true, agreed);
                } else {
                    app.end_waiting();
                }
                if self.windows.values().any(|app| app.awaits_host(agreed)) {
                    return Task::none();
                }
            }
            Some(Pending::Asking { .. }) => return self.withdraw_quit_question_if_saved(),
            None => return Task::none(),
        }
        match self.quitting.take() {
            Some(Pending::Confirming { agreed, .. }) => self.decide_quit(agreed),
            _ => Task::none(),
        }
    }

    /// A quit's question whose edits every window has saved by now no
    /// longer stands: it is withdrawn and its sheet ended, and the quit goes
    /// on as that ends it — once, whatever message found it so
    /// ([`Asked::ending`]).
    fn withdraw_quit_question_if_saved(&mut self) -> Task<Shell> {
        if let Some(Pending::Asking { on, asked }) = &mut self.quitting
            && !asked.ending
            && self.windows.values().all(|app| saved(app, &asked.agreed))
        {
            asked.ending = true;
            asked.withdraw();
            return self.platform.dismiss(*on).discard();
        }
        Task::none()
    }

    /// The close or quit waiting under `ticket` has waited its grace for
    /// the hosts: it goes on, and asks about what they have not confirmed.
    fn waited(&mut self, ticket: u64) -> Task<Shell> {
        let window = self
            .closing
            .iter()
            .find(|(_, close)| close.pending.waits(ticket))
            .map(|(id, _)| *id);
        if let Some(id) = window
            && let Some(Close {
                pending: Pending::Confirming { agreed, .. },
                by,
            }) = self.closing.remove(&id)
        {
            return self.decide_close(id, by, agreed);
        }
        if self.quitting.as_ref().is_some_and(|q| q.waits(ticket))
            && let Some(Pending::Confirming { agreed, .. }) = self.quitting.take()
        {
            return self.decide_quit(agreed);
        }
        // It went ahead already, or a quit took it over.
        Task::none()
    }

    /// Quit: once every window has sent what its journal holds and the
    /// hosts have answered, or the grace is over — and once the user has
    /// agreed to lose what they would leave unsaved, asked once, for every
    /// window, before anything is torn down ([`Clew::send_then_quit`]).
    fn quit(&mut self) -> Task<Shell> {
        // It is under way already: its question is up, and answered there,
        // or it waits on the hosts.
        if self.quitting.is_some() {
            return Task::none();
        }
        self.send_then_quit(HashSet::new())
    }

    /// What `pick` says of each window it says something of: one entry per
    /// window, in the order of their projects.
    fn everywhere(&self, pick: impl Fn(&App) -> Option<UnsavedEdits>) -> Vec<UnsavedEdits> {
        let mut lost: Vec<UnsavedEdits> = self.windows.values().filter_map(pick).collect();
        lost.sort_by(|a, b| a.project.cmp(&b.project));
        lost
    }

    /// Quit, losing `agreed` — the edits the user agreed to lose; none when
    /// nothing was asked. It takes over every close under way, and what
    /// their users agreed to lose. Every window sends what its journal
    /// holds, and clew waits for the hosts' answers to all of it but
    /// `agreed` — and to an agreed edit that one made since waits behind —
    /// up to the grace, as a close does ([`Clew::send_then_close`]); then it
    /// goes on ([`Clew::decide_quit`]).
    fn send_then_quit(&mut self, agreed: HashSet<String>) -> Task<Shell> {
        let (dismissed, agreed) = self.drop_closes(agreed);
        for app in self.windows.values_mut() {
            app.flush_remote_edits();
        }
        let mut waits = false;
        for app in self.windows.values_mut() {
            if app.awaits_host(&agreed) {
                app.show_waiting(true, &agreed);
                waits = true;
            } else {
                // A close the quit took over, waiting no more: its line
                // said the window waited, while the quit waited elsewhere.
                app.end_waiting();
            }
        }
        let next = if waits {
            let ticket = self.ticket();
            self.quitting = Some(Pending::Confirming { ticket, agreed });
            self.wait_grace(ticket)
        } else {
            self.decide_quit(agreed)
        };
        dismissed.chain(next)
    }

    /// The hosts have answered what the quit sent, or the grace is over:
    /// clew quits — unless the windows would leave edits unsaved beyond
    /// `agreed`. Those are asked about, every window's in one question.
    fn decide_quit(&mut self, agreed: HashSet<String>) -> Task<Shell> {
        for app in self.windows.values_mut() {
            app.end_waiting();
        }
        let lost = self.everywhere(App::unsaved_edits);
        if covered(&agreed, &lost) {
            return self.quit_now();
        }
        self.ask_quit(lost, agreed)
    }

    /// Ask whether clew may quit and lose `lost` (a window's worth each) —
    /// and `agreed`, the edits the user agreed to lose already — in a sheet
    /// on the window the user is in. It takes the place of the windows' own
    /// questions, which [`Clew::send_then_quit`] withdrew.
    fn ask_quit(&mut self, lost: Vec<UnsavedEdits>, agreed: HashSet<String>) -> Task<Shell> {
        let present = |id: &window::Id| self.windows.contains_key(id);
        let Some(on) = self
            .focused
            .filter(present)
            .or_else(|| self.windows.keys().next().copied())
        else {
            // No window, so nothing to lose.
            return self.quit_now();
        };
        let (title, message) = crate::app::quit_question(&lost);
        let question = Question {
            title,
            message,
            keep: crate::i18n::lookup(CANCEL_QUIT),
            lose: crate::i18n::lookup(QUIT_ANYWAY),
        };
        let asked = Asked::new(self.ticket(), &lost, agreed);
        let by = if self.terminating {
            Asker::System
        } else {
            Asker::User
        };
        let task = self.ask_on(on, question, &asked, by);
        self.quitting = Some(Pending::Asking { on, asked });
        task
    }

    /// Drop every close under way — a quit takes them over — and return
    /// `agreed` with what their users agreed to lose added. The questions
    /// of those that ask are withdrawn, and their sheets ended: none stays up
    /// beside the quit's, none is begun after it, and no window is closed
    /// under one.
    fn drop_closes(&mut self, mut agreed: HashSet<String>) -> (Task<Shell>, HashSet<String>) {
        let mut dismissed = Vec::new();
        for (id, close) in self.closing.drain() {
            // Held, as a close asked for while the quit goes on is: the
            // window closes as asked should the quit be cancelled. Dropped,
            // it stayed open — while one asked for after the quit closed.
            self.held_closes.entry(id).or_insert(close.by);
            match close.pending {
                Pending::Confirming { agreed: theirs, .. } => agreed.extend(theirs),
                Pending::Asking { asked, .. } => {
                    asked.withdraw();
                    agreed.extend(asked.agreed);
                    dismissed.push(self.platform.dismiss(id).discard());
                }
            }
        }
        (Task::batch(dismissed), agreed)
    }

    /// Question `ticket`'s sheet ended, as `answer` says. A window's: it
    /// closes — once its host has confirmed the rest — when the user chose
    /// to lose what it named, and stays otherwise. A quit's: it goes on the
    /// same way when they chose to lose what it named, and is cancelled
    /// otherwise, and so is the terminate macOS asked for. An edit made while
    /// the question was up was not in it, so it is asked about in a new one
    /// rather than lost unasked. Kept, the window is in use again, and the
    /// edits given up that the question named are not kept to be named
    /// again ([`App::stop_keeping_lost_edits`]) — unless a close or a quit
    /// still under way may close it yet, whose question names them.
    ///
    /// A sheet clew ended because what it named was saved meanwhile
    /// ([`Clew::settle`]) goes on as if it had been answered — unless the
    /// user's own answer ended it first, which stands: a click on Keep
    /// Window Open keeps the window, whatever was saved after it.
    fn answered(&mut self, ticket: u64, answer: Answer) -> Task<Shell> {
        let window = self
            .closing
            .iter()
            .find(|(_, close)| close.pending.asks(ticket))
            .map(|(id, _)| *id);
        if let Some(id) = window
            && let Some(Close {
                pending: Pending::Asking { asked, .. },
                by,
            }) = self.closing.remove(&id)
        {
            return match answer {
                Answer::Lose => self.send_then_close(id, by, asked.lost()),
                Answer::Ended if asked.ending => self.send_then_close(id, by, asked.agreed),
                // Kept: its transport sends the edits once it is back. In
                // use again — unless a quit under way closes it yet, whose
                // question may name what it gave up: that stays kept for it.
                // Ended here, the quit's question was found to stand over
                // nothing, and went on over the user's Keep.
                Answer::Keep | Answer::Ended => {
                    if self.quitting.is_none()
                        && let Some(app) = self.windows.get_mut(&id)
                    {
                        app.stop_keeping_lost_edits();
                    }
                    Task::none()
                }
            };
        }
        if self.quitting.as_ref().is_some_and(|q| q.asks(ticket))
            && let Some(Pending::Asking { asked, .. }) = self.quitting.take()
        {
            return match answer {
                Answer::Lose => self.send_then_quit(asked.lost()),
                Answer::Ended if asked.ending => self.send_then_quit(asked.agreed),
                // The windows whose own close goes on — under way, or asked
                // for while the quit went on — may close yet: what they gave
                // up stays kept for the question asked before they do. Ended
                // with the quit, it went unnamed, and they closed unasked.
                // The rest are in use again.
                Answer::Keep | Answer::Ended => {
                    for (id, app) in self.windows.iter_mut() {
                        if !self.closing.contains_key(id) && !self.held_closes.contains_key(id) {
                            app.stop_keeping_lost_edits();
                        }
                    }
                    self.quit_cancelled()
                }
            };
        }
        // A question withdrawn since: its window went, or a quit took its
        // place.
        Task::none()
    }

    /// The quit was cancelled. When macOS asked for it, AppKit is told clew
    /// stays; and the windows asked to close while it went on close as
    /// asked, now that it does not take them.
    fn quit_cancelled(&mut self) -> Task<Shell> {
        self.relaunch = false;
        if std::mem::take(&mut self.terminating) {
            self.platform.reply_terminate(false);
        }
        for app in self.windows.values_mut() {
            app.on_quit_cancelled();
        }
        let held: Vec<(window::Id, Asker)> = self.held_closes.drain().collect();
        let closes: Vec<Task<Shell>> = held
            .into_iter()
            .map(|(id, by)| self.request_close(id, by))
            .collect();
        Task::batch(closes)
    }

    /// Tear every window down and close it, then exit once the teardowns
    /// are done — the user agreed, or there was nothing to ask.
    ///
    /// The windows go here, rather than by closing each one and waiting for
    /// its `Closed`: an exit that only happens once the window map empties
    /// is an exit that never happens if one close is dropped, and a quit
    /// that can hang is worse than the leak it was meant to fix.
    fn quit_now(&mut self) -> Task<Shell> {
        // The windows asked to close meanwhile go with the rest.
        self.held_closes.clear();
        let ids: Vec<window::Id> = self.windows.keys().copied().collect();
        let closed: Vec<Task<Shell>> = ids.into_iter().map(|id| self.close_window(id)).collect();
        Task::batch([Task::batch(closed), self.exit_if_done()])
    }

    /// Tear window `id` down and close it, now: its `App` goes, so the
    /// window is not usable for the moment it stays on screen.
    ///
    /// Dropping the `App` is NOT enough to end the work the window started.
    /// Its debug adapter — and the debuggee that adapter launched — are
    /// processes owned by the startup stream, which iced keeps draining from
    /// the daemon's runtime after the window is gone; the stream's only
    /// cancellation seam is the run counter `on_window_closed` bumps. Without
    /// the teardown a locally spawned adapter (dlv, js-debug, or any adapter
    /// when no clew-server resolved) kept running with no window left to stop
    /// it.
    ///
    /// Every sheet on the window is ended before it closes — a question's,
    /// and a file picker's, which is a sheet on the window it was opened
    /// from: AppKit is left none to show, or finish, on a window that is
    /// gone. A question on it goes with it, withdrawn; a quit's is asked
    /// again, on a window still there, if one still has edits to ask about.
    fn close_window(&mut self, id: window::Id) -> Task<Shell> {
        let Some(mut app) = self.windows.remove(&id) else {
            return Task::none();
        };
        crate::ui::jump::forget(Some(id));
        self.born_for.remove(&id);
        if self.focused == Some(id) {
            self.focused = self.windows.keys().next().copied();
        }
        // The microphone it waited for "Hey, Clew" with is the window in
        // front's to wait with now — unless Clew is quitting.
        if let Some(mic) = app.give_up_waiting() {
            match self.focused {
                Some(front) if self.quitting.is_none() && !self.terminating => {
                    wait_in_front(self, front, Some(mic));
                }
                _ => drop(mic.stop()),
            }
        }
        self.held_closes.remove(&id);
        if let Some(Close {
            pending: Pending::Asking { asked, .. },
            ..
        }) = self.closing.remove(&id)
        {
            asked.withdraw();
        }
        let requit = match self.quitting.take() {
            Some(Pending::Asking { on, asked }) if on == id => {
                asked.withdraw();
                Some(asked.agreed)
            }
            quitting => {
                self.quitting = quitting;
                None
            }
        };
        let appearance = crate::theme::revision();
        let teardown = app
            .on_window_closed()
            .teardown
            .map(move |m| Shell::Window(id, m));
        // Its preview put back: the others repaint (see `update`).
        let resync = if crate::theme::revision() == appearance {
            Task::none()
        } else {
            Task::batch(self.windows.keys().map(|other| {
                Task::done(Shell::Window(
                    *other,
                    Message::Settings(SettingsMsg::ThemeResynced),
                ))
            }))
        };
        let close = self
            .platform
            .dismiss(id)
            .discard()
            .chain(iced::window::close(id));
        let closed = Task::batch([close, self.track(teardown), resync]);
        match requit {
            Some(agreed) => Task::batch([closed, self.send_then_quit(agreed)]),
            // With it gone, a quit's question may stand over nothing
            // unsaved: Close Anyway on a window's own question under it
            // left it up until some other message came.
            None => Task::batch([closed, self.withdraw_quit_question_if_saved()]),
        }
    }

    /// Run `teardown` under a ticket the exit waits for
    /// ([`Clew::exit_if_done`]): done once it has finished and every
    /// clew-server has been reaped, or once its grace is over, whichever
    /// comes first.
    ///
    /// `chain`, not `Task::batch`: a batch is a `SelectAll`, which sequences
    /// nothing, so an exit batched with the teardown won every time — the
    /// teardown needs a request and a response — and abandoned the adapter.
    /// The servers are waited for the same way: the windows released their
    /// transports (`App::on_window_closed`), each server has seen EOF, and
    /// its grace runs as a task on this runtime — exiting at once shut the
    /// runtime down under it, and every server was SIGKILLed a moment after
    /// its EOF, before reaping its language servers. The grace is the
    /// counterweight: nothing may make quitting depend on an adapter
    /// answering or a server exiting.
    fn track(&mut self, teardown: Task<Shell>) -> Task<Shell> {
        let ticket = self.ticket();
        self.tearing_down.insert(ticket);
        let reaped = self.platform.servers_reaped();
        let grace = self.platform.grace();
        Task::batch([
            teardown
                .chain(Task::future(reaped).discard())
                .chain(Task::done(Shell::TornDown(ticket))),
            // Built inside the future so no timer is armed (and no runtime is
            // required) until this actually runs.
            Task::future(async move { tokio::time::sleep(grace).await })
                .discard()
                .chain(Task::done(Shell::TornDown(ticket))),
        ])
    }

    /// Teardown `ticket` is over.
    fn torn_down(&mut self, ticket: u64) -> Task<Shell> {
        // Its other arm — the grace, or the teardown — came first.
        if !self.tearing_down.remove(&ticket) {
            return Task::none();
        }
        self.exit_if_done()
    }

    /// Exit, once nothing is left to wait for: no window, and no teardown
    /// still running. A window opened meanwhile — New Window works from the
    /// menu with none open — keeps clew running, and so does one a quit's
    /// teardown did not see coming: when macOS asked for that quit, AppKit is
    /// told clew stays. An exit macOS asked for is AppKit's to carry out, and
    /// it is answered instead.
    fn exit_if_done(&mut self) -> Task<Shell> {
        if self.exiting || !self.tearing_down.is_empty() {
            return Task::none();
        }
        if !self.windows.is_empty() {
            if self.terminating && self.quitting.is_none() {
                return self.quit_cancelled();
            }
            return Task::none();
        }
        self.exiting = true;
        if std::mem::take(&mut self.relaunch) {
            self.platform.relaunch_presenting_directly();
        }
        if std::mem::take(&mut self.terminating) {
            self.platform.reply_terminate(true);
            return Task::none();
        }
        iced::exit()
    }

    /// macOS asked to terminate: quit, and tell AppKit how that ends. A quit
    /// under way already takes it over — its outcome is AppKit's.
    fn terminate(&mut self) -> Task<Shell> {
        if self.exiting {
            // The exit is on its way: AppKit may as well carry it out.
            self.platform.reply_terminate(true);
            return Task::none();
        }
        self.terminating = true;
        self.quit()
    }
}

/// Open window `id` at `spot` — or, with none, in the middle of its screen at
/// the size every first window has.
///
/// `iced::window::open` by another road: it picks the window's id as it is
/// called, and this window's is known before where it goes is (its `App` is
/// in the shell under it from the moment it is asked for).
fn open_at(id: window::Id, spot: Option<Spot>) -> Task<window::Id> {
    let mut settings = crate::window_settings();
    if let Some(spot) = spot {
        settings.position = window::Position::Specific(spot.at);
        settings.size = spot.size;
    }
    iced_runtime::task::oneshot(move |opened| {
        iced_runtime::Action::Window(iced_runtime::window::Action::Open(id, settings, opened))
    })
}

pub fn update(clew: &mut Clew, message: Shell) -> Task<Shell> {
    match message {
        Shell::Window(id, msg) => {
            // Track focus so the menu / global actions hit the right window.
            if matches!(msg, Message::Window(WindowMsg::FocusChanged(true))) {
                clew.focused = Some(id);
                wait_in_front(clew, id, None);
            }
            // The window's close control and ⌘W ask the shell, which asks
            // about the edits the window would leave unsaved before it lets
            // it go.
            if matches!(msg, Message::Window(WindowMsg::Close)) {
                return clew.request_close(id, Asker::User);
            }
            // Another window, asked for in this one — its ☰ menu's row, the
            // palette's command, Ctrl+N: the shell's to open, as the menu
            // bar's New Window is. The window is told too, which puts away
            // the menu it was asked from.
            if matches!(msg, Message::Window(WindowMsg::NewWindow)) {
                let told = match clew.windows.get_mut(&id) {
                    Some(app) => app.update(msg).map(move |m| Shell::Window(id, m)),
                    None => Task::none(),
                };
                return Task::batch([told, clew.open_window(false, None)]);
            }
            // A folder picked — in the dialog, from the folders opened
            // before — opens in the window that should have it, which is
            // not always the one it was picked in.
            let picked = match &msg {
                Message::Project(ProjectMsg::FolderPicked(Some(root))) => Some((root, false)),
                Message::Project(ProjectMsg::OpenInstead(root)) => Some((root, true)),
                _ => None,
            };
            if let Some((root, instead)) = picked {
                if let Some(placed) = clew.place_folder(id, root, instead) {
                    return placed;
                }
                // Its own to open: a window used so is no longer one that
                // is there only for the folder it was opened for.
                clew.born_for.remove(&id);
            }
            // The tour, begun in a window of its own: the project open in
            // this one stays as it is.
            if let Message::Tutorial(TutorialMsg::InNewWindow(start)) = msg {
                let (tour, opened) = clew.open(false, None);
                return Task::batch([
                    opened,
                    Task::done(Shell::Window(
                        tour,
                        Message::Tutorial(TutorialMsg::BeginIn(start)),
                    )),
                ]);
            }
            // iced draws in software a window made for a DirectComposition
            // visual, which shows none of it (`app::corners`): it found no
            // GPU to draw with after all. Clew quits, as ⌘Q does, and starts
            // again as it exits, presenting its windows directly — opaque,
            // rounded by Windows. Once, whichever windows say so.
            if matches!(msg, Message::Window(WindowMsg::SoftwareRenderer(true)))
                && clew.platform.presents_through_visual()
                && !clew.relaunch
            {
                clew.relaunch = true;
                let recorded = match clew.windows.get_mut(&id) {
                    Some(app) => app.update(msg).map(move |m| Shell::Window(id, m)),
                    None => Task::none(),
                };
                return Task::batch([recorded, update(clew, Shell::Quit)]);
            }
            // The update helper is installed and waits for this PROCESS to
            // exit, so the quit that follows is the whole app's: every window's
            // teardown, exactly like ⌘Q. Quitting from inside the installing
            // window used to tear down that window alone and leave the other
            // windows' debug adapters and debuggees running. This holds even
            // when the installing window has closed since — the helper is
            // waiting either way. Like ⌘Q, it asks first when a window holds
            // edits it cannot send; the helper waits a minute for the exit
            // (`EXIT_WAIT_TICKS`), and swaps nothing if the quit is cancelled
            // or comes later.
            if matches!(msg, Message::Updater(UpdaterMsg::Installed(Ok(())))) {
                let recorded = match clew.windows.get_mut(&id) {
                    Some(app) => app.update(msg).map(move |m| Shell::Window(id, m)),
                    None => Task::none(),
                };
                return Task::batch([recorded, update(clew, Shell::Quit)]);
            }
            // The appearance palette is process-global while `App`s are not,
            // so one window changing it repaints all of them — but only the
            // acting window learns of it. The others kept a stale preference
            // and, worse, kept their cached diagram SVGs in the previous
            // colors indefinitely. Watch the global revision across this
            // window's update and tell the rest to catch up.
            let before = crate::theme::revision();
            // Same for the keymap: a rebind lands in the acting window's copy.
            let keymap_before = clew.windows.get(&id).map(|app| app.keymap.stamp());
            // And the voice settings: a model chosen in one window was not
            // the others', which listened for the old one and, saving any
            // voice setting of their own, wrote it back over the choice.
            let voice_before = clew.windows.get(&id).map(|app| app.voice.prefs.clone());
            // And the plugins: one installed, turned off or removed in one
            // window was still offered — and run — in the others.
            let plugins_before = crate::app::plugins::store_revision();
            // And Rust for building plugins, set up or removed in one window
            // while another offered to install it again.
            let toolchain_before = crate::app::plugins::toolchain_revision();
            // And the language, which the menu bar is built in.
            #[cfg(target_os = "macos")]
            let lang_before = crate::i18n::current();
            // And what else is chosen for every window (`App::shared`), and
            // the folders opened before, which each window offers.
            let shared_before = clew.windows.get(&id).map(App::shared);
            let recent_before = clew.windows.get(&id).map(recent_stamp);
            // A window opened for a folder, told that folder is not to be
            // opened: the first open's question, closed.
            let refused = match &msg {
                Message::Project(ProjectMsg::ConsentDenied(root)) => {
                    clew.born_for.get(&id) == Some(root)
                }
                _ => false,
            };
            let task = match clew.windows.get_mut(&id) {
                Some(app) => app.update(msg).map(move |m| Shell::Window(id, m)),
                // The window is gone; its async work is not. iced keeps
                // draining the streams it started. Its update download was
                // aborted as it closed (`App::on_window_closed`), but a result
                // already on its way still lands here, with nobody left to
                // install it — a whole release image, in a per-attempt
                // directory nothing else ever visits. Dropping the message has
                // to mean dropping the bytes too.
                None => {
                    if let Message::Updater(UpdaterMsg::Downloaded {
                        result: Ok(dmg), ..
                    }) = &msg
                    {
                        crate::updater::discard_download(dmg);
                    }
                    Task::none()
                }
            };
            let keymap_after = clew.windows.get(&id).map(|app| app.keymap.stamp());
            if keymap_before.is_some() && keymap_after != keymap_before {
                adopt_keymap(clew, id);
            }
            let task = match (shared_before, clew.windows.get(&id).map(App::shared)) {
                (Some(before), Some(after)) if before != after => {
                    Task::batch([task, share(clew, id)])
                }
                _ => task,
            };
            if recent_before.is_some() && clew.windows.get(&id).map(recent_stamp) != recent_before {
                adopt_recent(clew, id);
            }
            // The folder a window was opened for is open in it: it is a
            // window like any other from here. Or it was refused, and the
            // window has nothing else to be there for — it goes, unless it
            // is the last one, which closing would quit clew by.
            if !clew.born_for.is_empty()
                && clew
                    .windows
                    .get(&id)
                    .is_some_and(|app| app.proj.project.is_some())
            {
                clew.born_for.remove(&id);
            }
            let empty = clew
                .windows
                .get(&id)
                .is_some_and(|app| app.proj.project.is_none() && app.pending_consent.is_none());
            let task = if refused && empty && clew.windows.len() > 1 {
                Task::batch([task, clew.request_close(id, Asker::User)])
            } else {
                task
            };
            let voice_after = clew.windows.get(&id).map(|app| app.voice.prefs.clone());
            if voice_before.is_some() && voice_after != voice_before {
                adopt_voice_prefs(clew, id);
            }
            follow_listening(clew);
            // The menu bar speaks the language it was built in: a language
            // chosen in Settings rebuilds it.
            #[cfg(target_os = "macos")]
            {
                if crate::i18n::current() != lang_before
                    && let Some(app) = clew.windows.get(&id)
                {
                    crate::macos::menu::rebuild(&app.keymap);
                }
            }
            let task = if crate::theme::revision() == before {
                task
            } else {
                let resync: Vec<Task<Shell>> = clew
                    .windows
                    .keys()
                    .copied()
                    .filter(|other| *other != id)
                    .map(|other| {
                        Task::done(Shell::Window(
                            other,
                            Message::Settings(SettingsMsg::ThemeResynced),
                        ))
                    })
                    .collect();
                Task::batch([task, Task::batch(resync)])
            };
            let task = if crate::app::plugins::store_revision() == plugins_before {
                task
            } else {
                let reload: Vec<Task<Shell>> = clew
                    .windows
                    .keys()
                    .copied()
                    .filter(|other| *other != id)
                    .map(|other| {
                        Task::done(Shell::Window(
                            other,
                            Message::Plugin(crate::app::plugins::PluginMsg::StoreChanged),
                        ))
                    })
                    .collect();
                Task::batch([task, Task::batch(reload)])
            };
            let task = if crate::app::plugins::toolchain_revision() == toolchain_before {
                task
            } else {
                let recheck: Vec<Task<Shell>> = clew
                    .windows
                    .keys()
                    .copied()
                    .filter(|other| *other != id)
                    .map(|other| {
                        Task::done(Shell::Window(
                            other,
                            Message::Plugin(crate::app::plugins::PluginMsg::ToolchainChanged),
                        ))
                    })
                    .collect();
                Task::batch([task, Task::batch(recheck)])
            };
            // It may have been the host's answer a close or a quit waits on.
            Task::batch([task, clew.settle(id)])
        }
        Shell::ToFocused(msg) => match clew.focused {
            Some(id) => update(clew, Shell::Window(id, msg)),
            None => Task::none(),
        },
        Shell::NewWindow => clew.open_window(false, None),
        Shell::Opened(id, size) => {
            // Strip the OS chrome to the frameless look and round the corners,
            // and install the native menu bar (both main-thread; the menu once,
            // from the keymap — later keymap changes rebuild it, see
            // `adopt_keymap`), and the answer to macOS's terminate requests.
            #[cfg(target_os = "macos")]
            {
                crate::macos::configure_frameless(crate::macos::WINDOW_RADIUS);
                if let Some(app) = clew.windows.get(&id) {
                    crate::macos::menu::install_once(&app.keymap);
                }
                crate::macos::appearance::install_once();
                crate::macos::terminate::install_once();
            }
            let Some(app) = clew.windows.get_mut(&id) else {
                return Task::none();
            };
            // The size it opened at: a window the system opens at the size
            // it asked for is told of no resize (X11), and the frame round
            // it, its corners and all laid out in it go by its size. And
            // whether X composites it, for its corners (Wayland always
            // does; nothing to ask elsewhere), and on Windows no border of
            // the system's over them.
            Task::batch([
                app.on_window_resized(size),
                app.ask_composited(),
                app.leave_edges_clear(),
            ])
            .map(move |m| Shell::Window(id, m))
        }
        Shell::CloseRequested(id) => clew.request_close(id, Asker::Outside),
        Shell::Closed(id) => clew.close_window(id),
        // ⌘Q used to reach AppKit's `terminate:`, which calls `exit(0)` from
        // inside `-[NSApplication run]`: no window ever emitted `Closed`, so no
        // window's teardown ran, and no Rust destructor ran either — the debug
        // adapter and the program it launched were simply abandoned. Quit is
        // now the same teardown a window's close does, once per window, with
        // the exit sequenced after all of them.
        Shell::Quit => clew.quit(),
        Shell::Terminate => clew.terminate(),
        Shell::Answered { ticket, answer } => clew.answered(ticket, answer),
        Shell::Waited(ticket) => clew.waited(ticket),
        Shell::TornDown(ticket) => clew.torn_down(ticket),
    }
}

/// Per-window view: render that window's `App`, tagging its messages with the
/// window id. A named `fn` (not a closure) so the borrow's higher-ranked
/// lifetime checks under the daemon's `ViewFn`.
pub fn view(clew: &Clew, id: window::Id) -> Element<'_, Shell> {
    match clew.windows.get(&id) {
        Some(app) => app.view().map(move |m| Shell::Window(id, m)),
        None => iced::widget::text("").into(),
    }
}

pub fn title(clew: &Clew, id: window::Id) -> String {
    clew.windows
        .get(&id)
        .map(App::title)
        .unwrap_or_else(|| "clew".to_string())
}

pub fn theme(clew: &Clew, id: window::Id) -> Theme {
    clew.windows.get(&id).map(App::theme).unwrap_or_else(gone)
}

/// What a window is drawn with once its `App` is gone
/// ([`Clew::close_window`]), for the frame or two it stays on screen — its
/// sheets are ended first, then it closes: nothing. Its surface carries an
/// alpha channel (`crate::window_settings`), so cleared to no colour at
/// all the window is gone to the eye from that frame on, as one that
/// closed at once is. iced's dark theme stood here, and every window
/// flashed dark as it closed — a light one most of all. Where the surface
/// is opaque (Windows, presenting directly) there is no clearing it away:
/// it is cleared to the app's own background, not to another theme's.
fn gone() -> Theme {
    let theme = crate::theme::app_theme();
    let palette = theme.palette();
    let opaque = cfg!(target_os = "windows") && !crate::app::corners::through_visual();
    Theme::custom(
        "clew-gone".to_string(),
        iced::theme::Palette {
            background: if opaque {
                palette.background
            } else {
                // Black with no alpha: nothing, whether the surface takes
                // its colours premultiplied or not.
                iced::Color::TRANSPARENT
            },
            ..palette
        },
    )
}

/// What a window is cleared to before it is drawn: on Linux, and on Windows
/// where the window presents through a visual (`app::corners`), nothing, so
/// the corners Clew leaves clear show the desktop (`ui::window_radius_for`)
/// — its view covers all the rest; elsewhere iced's own, the theme's
/// background.
pub fn style(_: &Clew, theme: &Theme) -> iced::theme::Style {
    let style = <Theme as iced::theme::Base>::base(theme);
    if cfg!(all(unix, not(target_os = "macos"))) || crate::app::corners::through_visual() {
        iced::theme::Style {
            background_color: iced::Color::TRANSPARENT,
            ..style
        }
    } else {
        style
    }
}

/// Hand the keymap `from` just changed to every other window, and rebuild the
/// menu bar from it.
///
/// Rebinding writes the global config, but each window dispatches with its own
/// in-memory copy, loaded when it opened: before this, the other windows kept
/// firing the old chords until they were reopened, and the menu — built once —
/// kept owning the old key equivalents forever.
fn adopt_keymap(clew: &mut Clew, from: window::Id) {
    let Some(keymap) = clew.windows.get(&from).map(|app| app.keymap.clone()) else {
        return;
    };
    for (other, app) in clew.windows.iter_mut() {
        if *other != from {
            app.keymap = keymap.clone();
        }
    }
    #[cfg(target_os = "macos")]
    crate::macos::menu::rebuild(&keymap);
}

/// The microphone waiting for "Hey, Clew" waits in the window in front:
/// the window called is the one looked at. The one already waiting
/// elsewhere — or `mic`, one handed over — moves there, rather than another
/// being opened: opening one takes a moment, and its echo canceller would
/// learn the room again. Not while a window listens — two would hear what
/// is said next.
fn wait_in_front(clew: &mut Clew, front: window::Id, mut mic: Option<Box<dyn Listening>>) {
    // One that cannot wait takes none from the window that can.
    let wanted = clew
        .windows
        .get(&front)
        .is_some_and(|app| app.can_wait() && !app.voice.wake.is_waiting());
    if !wanted || clew.windows.values().any(|app| app.voice.mic_on) {
        if let Some(mic) = mic {
            drop(mic.stop());
        }
        return;
    }
    for (id, app) in clew.windows.iter_mut() {
        if *id != front
            && let Some(waited) = app.give_up_waiting()
            && let Some(extra) = mic.replace(waited)
        {
            drop(extra.stop());
        }
    }
    if let Some(app) = clew.windows.get_mut(&front) {
        app.wait_with(mic);
    }
}

/// After a window's message: no window waits for "Hey, Clew" while one
/// listens — two would hear what is said next — and the one that does wait
/// is the window in front.
fn follow_listening(clew: &mut Clew) {
    if clew.windows.values().any(|app| app.voice.mic_on) {
        for app in clew.windows.values_mut() {
            app.stop_waiting();
        }
        return;
    }
    let waiting_behind = clew
        .windows
        .iter()
        .any(|(id, app)| Some(*id) != clew.focused && app.voice.wake.is_waiting());
    if waiting_behind && let Some(front) = clew.focused {
        wait_in_front(clew, front, None);
    }
}

/// Hand the voice settings of window `from` to every other window
/// ([`adopt_keymap`]'s way): one model, language and choice everywhere.
fn adopt_voice_prefs(clew: &mut Clew, from: window::Id) {
    let Some(prefs) = clew.windows.get(&from).map(|app| app.voice.prefs.clone()) else {
        return;
    };
    for (other, app) in clew.windows.iter_mut() {
        if *other != from {
            app.adopt_voice_prefs(prefs.clone());
        }
    }
}

/// Hand what window `from` just chose for every window ([`App::shared`]) to
/// the others, each by the message its own control would send
/// ([`App::follow`]) — run in it here, not sent round through the shell,
/// which would hand it on again.
fn share(clew: &mut Clew, from: window::Id) -> Task<Shell> {
    let Some(shared) = clew.windows.get(&from).map(App::shared) else {
        return Task::none();
    };
    let mut tasks = Vec::new();
    for (other, app) in clew.windows.iter_mut() {
        if *other == from {
            continue;
        }
        let other = *other;
        for message in app.follow(&shared) {
            tasks.push(app.update(message).map(move |m| Shell::Window(other, m)));
        }
    }
    Task::batch(tasks)
}

/// What tells one list of the folders opened before from another, without
/// keeping a copy of it across every message.
fn recent_stamp(app: &App) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    app.recent_folders.hash(&mut hasher);
    hasher.finish()
}

/// Hand the folders opened before, as window `from` has them now — one
/// opened in it, or taken off its list — to every other window: each
/// offered what it had read at launch, so a folder opened in one window was
/// not on the welcome screen of the next.
fn adopt_recent(clew: &mut Clew, from: window::Id) {
    let Some(recent) = clew
        .windows
        .get(&from)
        .map(|app| app.recent_folders.clone())
    else {
        return;
    };
    for (other, app) in clew.windows.iter_mut() {
        if *other != from {
            app.recent_folders = recent.clone();
        }
    }
}

/// Whether a key press reaches the window's key handler.
///
/// `listen_with` also sees events a focused widget already handled
/// (`Status::Captured`), and forwarding those unconditionally meant every key
/// typed into a text field ALSO drove the handler behind it: `j` moved the
/// code caret, `za` folded, `g` then `i` jumped to an implementation while the
/// user typed "git" into the search box. A captured press is therefore only
/// forwarded when the app must see it even with a field focused:
///
/// - Escape, so an overlay closes while its own input has focus (the input
///   captured the key to drop its focus);
/// - a ⌘-chord that is not one of the field's own editing chords, so ⌘P, ⌘F, …
///   work from inside any field. ⌘C/⌘X/⌘V/⌘A/⌘Z and ⌘/⌥/⌃ with an arrow are the
///   field's (copy, caret and word motion): forwarding ⌥← ran Back and ⌘C
///   overwrote the clipboard with the code selection. This is the same line
///   the menu bar draws when it decides which chords it may take away from
///   text fields (`Chord::menu_safe`).
fn forward_key(
    key: &keyboard::Key,
    modifiers: keyboard::Modifiers,
    status: iced::event::Status,
) -> bool {
    match status {
        iced::event::Status::Ignored => true,
        iced::event::Status::Captured => {
            matches!(
                key.as_ref(),
                keyboard::Key::Named(keyboard::key::Named::Escape)
            ) || (modifiers.command()
                && crate::keymap::Chord::from_event(key, modifiers).is_some_and(|c| c.menu_safe()))
        }
    }
}

/// The key the app is told was pressed: the character typed for a plain or
/// shifted press, which is what the code view's motions are spelled in;
/// the key itself, without its modifiers, for a chord with Ctrl, Alt or ⌘,
/// which is how shortcuts are spelled. iced gives the key without its
/// modifiers, so Shift+G arrived as "g" — `G` (to the end) began a `g`
/// prefix that ate the next key — and `$` as "4", `zR` and `zM` as `zr`
/// and `zm`: none of them ever ran. A letter Caps Lock alone made capital
/// is the letter pressed: with it on, `j` and `k` did nothing, and `gg` went
/// to the end of the file.
fn typed_key(
    key: keyboard::Key,
    modified_key: keyboard::Key,
    modifiers: keyboard::Modifiers,
) -> keyboard::Key {
    let chord = modifiers.command() || modifiers.control() || modifiers.alt() || modifiers.logo();
    match &modified_key {
        keyboard::Key::Character(typed) if !chord => {
            let capitalized = !modifiers.shift()
                && matches!(&key, keyboard::Key::Character(pressed)
                    if pressed.chars().all(char::is_lowercase)
                        && typed.as_str() == pressed.to_uppercase());
            if capitalized { key } else { modified_key }
        }
        _ => key,
    }
}

/// The Latin letter of each letter typed on a keyboard of another script,
/// by the key it is on: learned as keys are pressed ([`learn_latin`]).
static LATIN: std::sync::Mutex<Vec<(char, char)>> = std::sync::Mutex::new(Vec::new());

/// The Latin letter on the key that types `c`, a letter of another script
/// — as an American keyboard has them — once that key has been pressed:
/// jump mode's codes are spelled in Latin letters, and a Russian, Greek or
/// Hebrew keyboard types none.
pub(crate) fn latin_of(c: char) -> Option<char> {
    let c = c.to_lowercase().next().unwrap_or(c);
    let known = LATIN.lock().unwrap_or_else(|e| e.into_inner());
    known.iter().find(|(typed, _)| *typed == c).map(|(_, l)| *l)
}

/// `key`, a letter of another script, is typed by the key at `physical`:
/// kept for [`latin_of`].
pub(crate) fn learn_latin(key: &keyboard::Key, physical: keyboard::key::Physical) {
    use keyboard::key::{Code, Physical};
    let keyboard::Key::Character(typed) = key else {
        return;
    };
    let Some(c) = typed.chars().next().filter(|c| !c.is_ascii()) else {
        return;
    };
    let Physical::Code(code) = physical else {
        return;
    };
    let latin = match code {
        Code::KeyA => 'a',
        Code::KeyB => 'b',
        Code::KeyC => 'c',
        Code::KeyD => 'd',
        Code::KeyE => 'e',
        Code::KeyF => 'f',
        Code::KeyG => 'g',
        Code::KeyH => 'h',
        Code::KeyI => 'i',
        Code::KeyJ => 'j',
        Code::KeyK => 'k',
        Code::KeyL => 'l',
        Code::KeyM => 'm',
        Code::KeyN => 'n',
        Code::KeyO => 'o',
        Code::KeyP => 'p',
        Code::KeyQ => 'q',
        Code::KeyR => 'r',
        Code::KeyS => 's',
        Code::KeyT => 't',
        Code::KeyU => 'u',
        Code::KeyV => 'v',
        Code::KeyW => 'w',
        Code::KeyX => 'x',
        Code::KeyY => 'y',
        Code::KeyZ => 'z',
        _ => return,
    };
    let c = c.to_lowercase().next().unwrap_or(c);
    let mut known = LATIN.lock().unwrap_or_else(|e| e.into_inner());
    if !known.iter().any(|(typed, _)| *typed == c) {
        known.push((c, latin));
    }
}

/// Route a global runtime event to the shell message for the window it
/// occurred in. A named `fn` because `listen_with` takes a non-capturing one.
fn route(event: iced::Event, status: iced::event::Status, window: window::Id) -> Option<Shell> {
    match event {
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key,
            modified_key,
            physical_key,
            modifiers,
            repeat,
            ..
        }) => {
            learn_latin(&key, physical_key);
            learn_latin(&modified_key, physical_key);
            // A held Enter presses once: its repeats pressed again what the
            // first had just put up — the sheet a command opened, its main
            // button, unread — or a menu's row over and over.
            if repeat
                && matches!(
                    key.as_ref(),
                    keyboard::Key::Named(keyboard::key::Named::Enter)
                )
            {
                return None;
            }
            let key = typed_key(key, modified_key, modifiers);
            forward_key(&key, modifiers, status).then(|| {
                Shell::Window(
                    window,
                    Message::Editor(EditorMsg::KeyPressed(key, modifiers)),
                )
            })
        }
        iced::Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => Some(Shell::Window(
            window,
            Message::Editor(EditorMsg::ModifiersChanged(m)),
        )),
        iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)) => {
            Some(Shell::Window(window, Message::Editor(EditorMsg::SelectEnd)))
        }
        iced::Event::Window(iced::window::Event::Resized(size)) => Some(Shell::Window(
            window,
            Message::Window(WindowMsg::Resized(size)),
        )),
        iced::Event::Window(iced::window::Event::Opened { size, .. }) => {
            Some(Shell::Opened(window, size))
        }
        // A close the OS asks for only *asks* (iced is told to leave it to
        // us: `exit_on_close_request`), like ⌘W and clew's own red control.
        iced::Event::Window(iced::window::Event::CloseRequested) => {
            Some(Shell::CloseRequested(window))
        }
        iced::Event::Window(iced::window::Event::Closed) => Some(Shell::Closed(window)),
        // The window's focus and moves are told by its own view, ahead of
        // the press and release that come with them (`ui::placed::
        // watch_overlays`): from here they came after.
        _ => None,
    }
}

pub fn subscription(clew: &Clew) -> Subscription<Shell> {
    // Global input events, routed to the window they occurred in (`route`
    // decides which captured key presses still count).
    let events = iced::event::listen_with(route);

    let mut subs = vec![events];
    // Each window's own async subscriptions (its clew-server stream, refresh
    // tick), tagged with its window id. `with` (not a capturing `map`) carries
    // the id, since Subscription::map closures must not capture.
    for (&id, app) in &clew.windows {
        subs.push(
            app.window_subscription()
                .with(id)
                .map(|(id, m)| Shell::Window(id, m)),
        );
    }
    // The app-global menu bar (one, at the top of the screen): app commands go
    // to the focused window; New Window is handled by the shell.
    #[cfg(target_os = "macos")]
    subs.push(crate::macos::menu::subscription().map(shell_from_menu));
    // Live OS appearance changes (for the System theme) go to the focused window.
    #[cfg(target_os = "macos")]
    subs.push(crate::macos::appearance::subscription().map(Shell::ToFocused));
    // macOS's own requests to quit (the Dock, a log-out) are the shell's.
    #[cfg(target_os = "macos")]
    subs.push(crate::macos::terminate::subscription().map(|()| Shell::Terminate));

    Subscription::batch(subs)
}

/// Translate an app-global menu command into a shell message.
#[cfg(target_os = "macos")]
fn shell_from_menu(cmd: crate::macos::menu::MenuCmd) -> Shell {
    use crate::macos::menu::MenuCmd;
    match cmd {
        MenuCmd::App(m) => Shell::ToFocused(m),
        MenuCmd::NewWindow => Shell::NewWindow,
        MenuCmd::Quit => Shell::Quit,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ReadingMsg;
    use crate::app::tests::{
        blank_app, data_dir_override, fixture_project, host_confirms, host_confirms_one,
        host_fails_one, host_refuses_one, remote_app_with_unanswered_edits,
        remote_app_with_unsent_edits, scan_synchronously, take_room, test_dir,
    };
    use crate::{DebugSession, DebugStatus};
    use iced::futures::StreamExt;
    use iced::futures::channel::oneshot;
    use iced::futures::future::Shared;
    use iced::futures::stream::BoxStream;
    use iced_test::runtime::Action;
    use iced_test::runtime::window::Action as WindowAction;
    use std::cell::RefCell;
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    /// What a test's platform was asked, and how the test answers it.
    #[derive(Default)]
    struct Script {
        /// Every question whose sheet was begun, in order ([`Sheet`]).
        sheets: Arc<Mutex<Vec<Sheet>>>,
        /// The answers AppKit was given to its terminate requests, in order.
        replies: Vec<bool>,
        /// When the clew-servers are reaped ([`Runtime::hold_reap`]); at once
        /// when `None`.
        reaped: Option<Shared<BoxFuture<'static, ()>>>,
        /// A teardown's grace, and a close's for its host; longer than any
        /// test when `None`.
        grace: Option<Duration>,
        /// What happened on screen, in the order it did — recorded as the
        /// platform's tasks run, and as windows close: what
        /// [`Runtime::check_sheets`] holds against AppKit's rules.
        steps: Arc<Mutex<Vec<Step>>>,
        /// Whether the windows present through a visual
        /// ([`Platform::presents_through_visual`]).
        through_visual: bool,
        /// What the platform says of where a window opens beside another
        /// ([`Platform::beside`]).
        beside: Beside,
        /// The windows it was asked that about, and the size of each.
        asked_beside: Vec<(window::Id, Size)>,
    }

    /// A test's answer to where a window opens beside another.
    #[derive(Default, Clone, Copy)]
    enum Beside {
        /// Nowhere it can say: a window system that places windows itself.
        #[default]
        Unknown,
        /// There.
        At(Spot),
        /// No answer at all: the window asked about is one iced does not
        /// have.
        Silent,
    }

    /// A question whose sheet was begun.
    struct Sheet {
        /// The window its sheet is on.
        on: window::Id,
        question: Question,
        /// The way to answer it, until it is answered or its sheet ended.
        answer: Option<oneshot::Sender<Answer>>,
        /// Whether the shell withdrew it.
        withdrawn: Arc<AtomicBool>,
    }

    /// One thing that happened on screen.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Step {
        /// A window was brought where the user sees it, as far as who asked
        /// allows.
        Presented(window::Id, Asker),
        /// The `n`th question's sheet was begun on a window.
        Asked(window::Id, usize),
        /// The test answered the `n`th question.
        Answered(usize),
        /// The sheets on a window were ended.
        Dismissed(window::Id),
        /// A window was closed.
        Closed(window::Id),
        /// Clew was started again, presenting its windows directly.
        Relaunched,
    }

    /// A test's platform: nothing is shown and nothing reaches AppKit — all
    /// of it goes to the script the test holds.
    struct Scripted(Rc<RefCell<Script>>);

    impl Platform for Scripted {
        fn present(
            &self,
            window: window::Id,
            asker: Asker,
            withdrawn: Arc<AtomicBool>,
        ) -> Task<()> {
            let steps = self.0.borrow().steps.clone();
            Task::future(async move {
                if !withdrawn.load(Ordering::SeqCst) {
                    steps.lock().unwrap().push(Step::Presented(window, asker));
                }
            })
        }

        /// As the native sheet does: unless withdrawn by then, the sheets on
        /// the window end, and then this one is begun. Ending a question that
        /// still stands is the shell's mistake, and fails the test there.
        fn ask(
            &self,
            window: window::Id,
            question: Question,
            withdrawn: Arc<AtomicBool>,
        ) -> Task<Answer> {
            let (sheets, steps) = {
                let script = self.0.borrow();
                (script.sheets.clone(), script.steps.clone())
            };
            let (answer, answered) = oneshot::channel();
            Task::future(async move {
                if withdrawn.load(Ordering::SeqCst) {
                    return None;
                }
                let mut sheets = sheets.lock().unwrap();
                let mut steps = steps.lock().unwrap();
                let n = sheets.len();
                let mut ended = false;
                for (up, sheet) in sheets.iter_mut().enumerate() {
                    if sheet.on == window
                        && let Some(answer) = sheet.answer.take()
                    {
                        assert!(
                            sheet.withdrawn.load(Ordering::SeqCst),
                            "question {up} still stood when question {n} ended it"
                        );
                        let _ = answer.send(Answer::Ended);
                        ended = true;
                    }
                }
                if ended {
                    steps.push(Step::Dismissed(window));
                }
                steps.push(Step::Asked(window, n));
                sheets.push(Sheet {
                    on: window,
                    question,
                    answer: Some(answer),
                    withdrawn,
                });
                Some(answered)
            })
            .then(|answered| match answered {
                Some(answered) => {
                    Task::future(async move { answered.await.unwrap_or(Answer::Ended) })
                }
                None => Task::done(Answer::Ended),
            })
        }

        /// As AppKit does: every sheet on the window ends, each answered as
        /// one no button ended.
        fn beside(&self, front: window::Id, size: Size) -> Task<Option<Spot>> {
            let mut script = self.0.borrow_mut();
            script.asked_beside.push((front, size));
            match script.beside {
                Beside::Unknown => Task::done(None),
                Beside::At(spot) => Task::done(Some(spot)),
                Beside::Silent => Task::none(),
            }
        }

        fn dismiss(&self, window: window::Id) -> Task<()> {
            let (sheets, steps) = {
                let script = self.0.borrow();
                (script.sheets.clone(), script.steps.clone())
            };
            Task::future(async move {
                for sheet in sheets.lock().unwrap().iter_mut() {
                    if sheet.on == window
                        && let Some(answer) = sheet.answer.take()
                    {
                        let _ = answer.send(Answer::Ended);
                    }
                }
                steps.lock().unwrap().push(Step::Dismissed(window));
            })
        }

        fn servers_reaped(&self) -> BoxFuture<'static, ()> {
            match &self.0.borrow().reaped {
                Some(reaped) => reaped.clone().boxed(),
                None => std::future::ready(()).boxed(),
            }
        }

        fn grace(&self) -> Duration {
            self.0.borrow().grace.unwrap_or(Duration::from_secs(3600))
        }

        fn reply_terminate(&self, terminate: bool) {
            self.0.borrow_mut().replies.push(terminate);
        }

        fn presents_through_visual(&self) -> bool {
            self.0.borrow().through_visual
        }

        fn relaunch_presenting_directly(&self) {
            self.0.borrow().steps.lock().unwrap().push(Step::Relaunched);
        }
    }

    /// A shell on a test's platform, whose questions are never answered.
    fn test_clew() -> Clew {
        Clew::new(Box::new(Scripted(Rc::default())))
    }

    /// A task [`Runtime`] runs, and whether it has woken since it was last
    /// polled.
    struct Running {
        stream: BoxStream<'static, Action<Shell>>,
        woken: Arc<Woken>,
    }

    /// Set when the task it wakes may go on.
    struct Woken(AtomicBool);

    impl iced::futures::task::ArcWake for Woken {
        fn wake_by_ref(woken: &Arc<Self>) {
            woken.0.store(true, Ordering::SeqCst);
        }
    }

    /// The daemon's runtime, as far as the shell's tests need one: the tasks
    /// `update` returns are run, and each action they take performed — a
    /// message delivered back to `update`, a window opened, or closed (and
    /// its `Closed` event delivered), an exit recorded. Every exit is checked
    /// as it is issued: no window left on screen or in the shell, and no
    /// question unanswered. And what reached the screen is checked against
    /// AppKit's rules for sheets ([`Runtime::check_sheets`]).
    struct Runtime {
        clew: Clew,
        script: Rc<RefCell<Script>>,
        /// The windows on screen.
        open: HashSet<window::Id>,
        /// The tasks still running: a question not answered, a grace not over.
        running: Vec<Running>,
        /// The exits iced was asked for.
        exits: usize,
        /// The windows a callback was asked to run on (`window::run`): where
        /// clew's own sheets are begun. None runs here.
        callbacks: Vec<window::Id>,
        /// The windows iced was asked to restore (un-minimize): how a window
        /// is brought forward where no callback does it (anywhere but macOS).
        restored: Vec<window::Id>,
        /// The windows iced was asked to open, in order, and where: `None`
        /// in the middle of the screen, at the size every first window has.
        opened: Vec<(window::Id, Option<Spot>)>,
    }

    impl Runtime {
        fn new() -> Runtime {
            let script = Rc::new(RefCell::new(Script::default()));
            Runtime::on(Box::new(Scripted(script.clone())), script)
        }

        /// A runtime for a shell on `platform`, whose script is `script`.
        fn on(platform: Box<dyn Platform>, script: Rc<RefCell<Script>>) -> Runtime {
            Runtime {
                clew: Clew::new(platform),
                script,
                open: HashSet::new(),
                running: Vec::new(),
                exits: 0,
                callbacks: Vec::new(),
                restored: Vec::new(),
                opened: Vec::new(),
            }
        }

        /// A window on screen, with `app` in it, the one the user is in.
        fn window(&mut self, mut app: App) -> window::Id {
            let id = window::Id::unique();
            app.main_window = Some(id);
            self.clew.windows.insert(id, app);
            self.clew.focused = Some(id);
            self.open.insert(id);
            id
        }

        /// Hold the clew-servers' reaping until the sender returned fires.
        fn hold_reap(&mut self) -> oneshot::Sender<()> {
            let (reap, reaped) = oneshot::channel::<()>();
            self.script.borrow_mut().reaped = Some(reaped.map(|_| ()).boxed().shared());
            reap
        }

        /// Deliver `message`, and run what follows as far as it goes
        /// without the user (or the clock).
        fn send(&mut self, message: Shell) {
            self.deliver(message);
            self.settle();
        }

        /// `update`, and the task it returns set running. An exit AppKit is
        /// told to carry out is checked like one iced is asked for.
        fn deliver(&mut self, message: Shell) {
            let replies = self.script.borrow().replies.len();
            let task = update(&mut self.clew, message);
            if self.script.borrow().replies[replies..].contains(&true) {
                self.check_exit();
            }
            self.run(task);
        }

        /// An exit is being issued: nothing may be on screen, in the shell,
        /// or waiting for an answer.
        fn check_exit(&self) {
            assert!(
                self.open.is_empty(),
                "an exit with windows on screen: {:?}",
                self.open
            );
            assert!(
                self.clew.windows.is_empty(),
                "an exit with windows in the shell"
            );
            assert!(
                self.clew.closing.is_empty() && self.clew.quitting.is_none(),
                "an exit with a question unanswered"
            );
        }

        fn run(&mut self, task: Task<Shell>) {
            if let Some(stream) = iced_test::runtime::task::into_stream(task) {
                self.running.push(Running {
                    stream,
                    woken: Arc::new(Woken(AtomicBool::new(true))),
                });
            }
        }

        /// Run the tasks until none can go on: each is polled again once it
        /// has woken — at once, for the yield every iced task starts with; on
        /// an answer, a reap or a timer, for the rest.
        fn settle(&mut self) {
            for _ in 0..100_000 {
                let Some(next) = self
                    .running
                    .iter()
                    .position(|task| task.woken.0.swap(false, Ordering::SeqCst))
                else {
                    self.check_sheets();
                    return;
                };
                let mut task = self.running.swap_remove(next);
                let waker = iced::futures::task::waker(task.woken.clone());
                match task
                    .stream
                    .poll_next_unpin(&mut std::task::Context::from_waker(&waker))
                {
                    std::task::Poll::Ready(Some(action)) => {
                        task.woken.0.store(true, Ordering::SeqCst);
                        self.running.push(task);
                        self.perform(action);
                    }
                    std::task::Poll::Ready(None) => {}
                    std::task::Poll::Pending => self.running.push(task),
                }
            }
            panic!("the shell's tasks never settle");
        }

        fn perform(&mut self, action: Action<Shell>) {
            match action {
                Action::Output(message) => self.deliver(message),
                Action::Window(WindowAction::Open(id, settings, opened)) => {
                    self.open.insert(id);
                    let spot = match settings.position {
                        window::Position::Specific(at) => Some(Spot {
                            at,
                            size: settings.size,
                        }),
                        _ => None,
                    };
                    self.opened.push((id, spot));
                    let _ = opened.send(id);
                }
                // Dropped unrun, as iced does for a window it no longer has.
                Action::Window(WindowAction::Run(id, _)) => self.callbacks.push(id),
                Action::Window(WindowAction::Minimize(id, false)) => self.restored.push(id),
                Action::Window(WindowAction::Close(id)) => {
                    self.step(Step::Closed(id));
                    // iced delivers the window's `Closed` event, once.
                    let was_open = self.open.remove(&id);
                    if was_open {
                        self.deliver(Shell::Closed(id));
                    }
                }
                Action::Exit => {
                    self.check_exit();
                    self.exits += 1;
                }
                _ => {}
            }
        }

        /// Record `step`.
        fn step(&self, step: Step) {
            self.script.borrow().steps.lock().unwrap().push(step);
        }

        /// What happened on screen so far.
        fn steps(&self) -> Vec<Step> {
            self.script.borrow().steps.lock().unwrap().clone()
        }

        /// What reached the screen, held against what AppKit does with
        /// sheets: a question is begun on a window brought where the user
        /// sees it first, never queued behind another question's sheet on
        /// the same window, and no window is closed with a sheet on it — an
        /// answer, or ending the window's sheets, takes a sheet down. Nor is
        /// a window closed without its sheets ended first: a file picker's
        /// sheet on it is not the shell's to see.
        fn check_sheets(&self) {
            let mut up: HashMap<window::Id, Vec<usize>> = HashMap::new();
            let mut presented: HashSet<window::Id> = HashSet::new();
            let mut ended: HashSet<window::Id> = HashSet::new();
            for step in self.steps() {
                match step {
                    Step::Presented(on, _) => {
                        presented.insert(on);
                    }
                    Step::Asked(on, n) => {
                        assert!(
                            presented.remove(&on),
                            "question {n} was begun on a window nobody may see"
                        );
                        let sheets = up.entry(on).or_default();
                        assert!(
                            sheets.is_empty(),
                            "question {n} was queued behind question {sheets:?} on its window"
                        );
                        sheets.push(n);
                        ended.remove(&on);
                    }
                    Step::Answered(n) => {
                        for sheets in up.values_mut() {
                            sheets.retain(|up| *up != n);
                        }
                    }
                    Step::Dismissed(on) => {
                        up.remove(&on);
                        ended.insert(on);
                    }
                    Step::Closed(on) => {
                        let sheets = up.remove(&on).unwrap_or_default();
                        assert!(
                            sheets.is_empty(),
                            "a window was closed under question {sheets:?}"
                        );
                        assert!(
                            ended.remove(&on),
                            "a window was closed without its sheets ended first"
                        );
                    }
                    Step::Relaunched => {}
                }
            }
        }

        /// Answer the question asked `n`th — `lose` its edits, or keep them —
        /// and run what follows.
        fn answer(&mut self, n: usize, lose: bool) {
            self.click(n, lose);
            self.settle();
        }

        /// The user answers the question asked `n`th — `lose` its edits, or
        /// keep them — and nothing has run since: the answer is on its way.
        fn click(&mut self, n: usize, lose: bool) {
            let sheet = self.script.borrow().sheets.lock().unwrap()[n]
                .answer
                .take()
                .expect("answered already, or its sheet ended");
            self.step(Step::Answered(n));
            let answer = if lose { Answer::Lose } else { Answer::Keep };
            sheet.send(answer).unwrap();
        }

        /// The questions asked so far, each with the window its sheet is on.
        fn asked(&self) -> Vec<(window::Id, Question)> {
            self.script
                .borrow()
                .sheets
                .lock()
                .unwrap()
                .iter()
                .map(|sheet| (sheet.on, sheet.question.clone()))
                .collect()
        }

        /// Whether question `n`'s sheet is still up: not answered, and not
        /// ended.
        fn is_up(&self, n: usize) -> bool {
            self.script.borrow().sheets.lock().unwrap()[n]
                .answer
                .is_some()
        }

        /// Whether window `id` is on screen and in the shell.
        fn is_open(&self, id: window::Id) -> bool {
            self.open.contains(&id) && self.clew.windows.contains_key(&id)
        }
    }

    /// An edit in the window the user is in — the note at `rel:line`
    /// removed — delivered the way the menu delivers its commands: to that
    /// window, its sheet up or not. Its journal holds the edit until a
    /// transport takes it.
    fn remove_bookmark(rel: &str, line: usize) -> Shell {
        Shell::ToFocused(Message::Reading(ReadingMsg::LineNoteRemove {
            rel: rel.into(),
            line,
        }))
    }

    /// A window whose journal holds edits no transport can take asks before
    /// it closes — in a sheet on itself, saying how many edits to what, in
    /// which project — and nothing is torn down while it asks. Keep Window
    /// Open, the default, keeps the window and its edits for a transport
    /// that comes back to send, and it asks again the next time. Its close
    /// control, ⌘W and the OS all ask. (The edits used to be lost with the
    /// window, and a notice said so once it was gone.)
    #[tokio::test]
    async fn a_window_with_unsent_edits_asks_before_it_closes_and_may_be_kept() {
        let mut rt = Runtime::new();
        let (app, project) = remote_app_with_unsent_edits("shell-close-keep", 2);
        let window = rt.window(app);
        let live = rt.clew.windows[&window].debug_run_live.clone();
        let before = live.load(Ordering::SeqCst);

        rt.send(Shell::Window(window, Message::Window(WindowMsg::Close)));
        let asked = rt.asked();
        let [(on, question)] = asked.as_slice() else {
            panic!("one question: {asked:?}");
        };
        assert_eq!(*on, window, "the sheet is on the window closing");
        assert_eq!(question.title, "2 changes are not saved to the host");
        assert!(
            question
                .message
                .contains(&format!("2 changes to notes in {project}")),
            "{}",
            question.message
        );
        assert_eq!(
            (question.keep, question.lose),
            ("Keep Window Open", "Close Anyway")
        );
        assert!(rt.is_open(window), "closed before the answer");
        assert_eq!(
            live.load(Ordering::SeqCst),
            before,
            "torn down before the answer"
        );
        // Asked again while it asks: its sheet is up already.
        rt.send(Shell::CloseRequested(window));
        assert_eq!(rt.asked().len(), 1);

        rt.answer(0, false);
        assert!(rt.is_open(window), "Keep Window Open closed it");
        assert_eq!(live.load(Ordering::SeqCst), before);
        let kept = rt.clew.windows[&window].unsaved_edits();
        assert_eq!(kept.map(|l| l.count), Some(2), "the edits went");
        assert_eq!(rt.exits, 0);

        // ⌘W, from the menu, and the OS ask the same.
        rt.send(Shell::ToFocused(Message::Window(WindowMsg::Close)));
        assert_eq!(rt.asked().len(), 2);
        rt.answer(1, false);
        rt.send(Shell::CloseRequested(window));
        assert_eq!(rt.asked().len(), 3);
        assert!(rt.is_open(window));
    }

    /// clew's own question is a sheet begun from the callback of the window
    /// it is about, which is brought forward first, from its callback too. A
    /// window gone before those callbacks run never gets it, and the answer
    /// is the default: the edits are kept.
    #[tokio::test]
    async fn a_sheet_is_begun_on_its_window_and_one_never_shown_keeps_the_edits() {
        let mut rt = Runtime::on(Box::new(Native), Rc::default());
        let (app, _) = remote_app_with_unsent_edits("shell-sheet-unshown", 1);
        let window = rt.window(app);
        rt.send(Shell::CloseRequested(window));
        // On macOS both are the window's callbacks; elsewhere iced brings the
        // window forward itself (restored; a close from outside does not take
        // the focus), and the sheet is the one callback.
        if cfg!(target_os = "macos") {
            assert_eq!(
                rt.callbacks,
                [window, window],
                "not brought forward, then a sheet, on the window closing"
            );
        } else {
            assert_eq!(rt.restored, [window], "not brought forward");
            assert_eq!(rt.callbacks, [window], "no sheet on the window closing");
        }
        assert!(rt.clew.closing.is_empty(), "never answered");
        assert!(rt.is_open(window), "closed on a question never shown");
        assert_eq!(rt.exits, 0);
    }

    /// Close Anyway tears the window down and closes it, at once: its debug
    /// run ends and its edits go. The last window closing exits clew once
    /// its teardown is over — with no question, and no notice, to wait for.
    #[tokio::test]
    async fn closing_anyway_tears_the_window_down_and_the_last_one_exits() {
        let mut rt = Runtime::new();
        let (mut app, _) = remote_app_with_unsent_edits("shell-close-anyway", 1);
        app.debug.session = Some(running_session());
        app.bump_debug_run();
        let live = app.debug_run_live.clone();
        let window = rt.window(app);
        let before = live.load(Ordering::SeqCst);

        rt.send(Shell::CloseRequested(window));
        assert_eq!(rt.asked().len(), 1);
        rt.answer(0, true);

        assert_ne!(
            live.load(Ordering::SeqCst),
            before,
            "the window's debug run outlived it"
        );
        assert!(!rt.open.contains(&window) && rt.clew.windows.is_empty());
        assert_eq!(rt.exits, 1, "the last window closed and clew stayed");
    }

    /// A window opened while the last one asks whether it may close keeps
    /// clew running once that one has closed. The exit used to be armed as
    /// the last window closed, and to fire once a notice was dismissed — and
    /// take a window opened meanwhile with it, its edits unreported and its
    /// debug adapter orphaned.
    #[tokio::test]
    async fn a_window_opened_while_a_close_is_asked_about_keeps_clew_running() {
        let mut rt = Runtime::new();
        let (app, _) = remote_app_with_unsent_edits("shell-close-opened", 1);
        let first = rt.window(app);
        rt.send(Shell::CloseRequested(first));
        rt.send(Shell::NewWindow);
        let second = rt.clew.focused.expect("the new window");
        assert!(second != first && rt.is_open(second));

        rt.answer(0, true);
        assert!(!rt.open.contains(&first));
        assert!(rt.is_open(second));
        assert_eq!(rt.exits, 0, "clew exited under the new window");

        // It has nothing to ask about: it goes at once, and clew with it.
        rt.send(Shell::CloseRequested(second));
        assert_eq!(rt.asked().len(), 1);
        assert_eq!(rt.exits, 1);
    }

    /// A new window runs on the keymap the open windows run on, not on what
    /// `config.toml` holds: building it reloaded the file, so a binding whose
    /// save failed (or a file another clew rewrote) gave the new window other
    /// chords than the rest.
    #[tokio::test]
    async fn a_new_window_joins_the_open_windows_keymap() {
        let mut rt = Runtime::new();
        let mut app = blank_app();
        let chord = crate::keymap::Chord::cmd('j');
        app.keymap.rebind(crate::keymap::Action::GotoLine, chord);
        let first = rt.window(app);
        rt.send(Shell::NewWindow);
        let second = rt.clew.focused.expect("the new window");
        assert!(second != first);
        assert_eq!(
            rt.clew.windows[&second]
                .keymap
                .chord(crate::keymap::Action::GotoLine),
            chord
        );
    }

    /// The tour asked for in a window with a project begins in a window of
    /// its own: the shell opens one, focused, and it opens the sample; the
    /// window that asked keeps what it has.
    #[tokio::test]
    async fn the_tour_begins_in_a_window_of_its_own() {
        let dir = test_dir("shell-tour-window");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let _env = data_dir_override(&dir);
        let sample = crate::app::tour_sample::place(&dir.join("tour")).unwrap();
        let mut rt = Runtime::new();
        let first = rt.window(blank_app());
        rt.send(Shell::Window(
            first,
            Message::Tutorial(TutorialMsg::InNewWindow(crate::app::tutorial::TourStart {
                sample: sample.clone(),
                fetch: Vec::new(),
            })),
        ));
        let second = rt.clew.focused.expect("the new window");
        assert!(second != first && rt.is_open(second));
        assert_eq!(rt.clew.windows[&second].tour_sample.as_ref(), Some(&sample));
        assert!(rt.clew.windows[&first].tour_sample.is_none());
    }

    /// A window with `root` open in it.
    fn window_on(rt: &mut Runtime, root: &Path) -> window::Id {
        let mut app = blank_app();
        scan_synchronously(&mut app, root.to_path_buf());
        assert!(
            app.proj.project.is_some(),
            "{} did not open",
            root.display()
        );
        rt.window(app)
    }

    /// The folder `id` is asked about before it is opened, or is reading.
    fn opening(rt: &Runtime, id: window::Id) -> Option<PathBuf> {
        let app = &rt.clew.windows[&id];
        app.pending_consent
            .clone()
            .or_else(|| app.pending_scan_root.clone())
    }

    /// Another window is asked for in a window — its ☰ menu's row, the
    /// palette's command, Ctrl+N — and the shell opens it, where the menu
    /// bar's New Window was the only way to one: a step from the window it
    /// was asked in, at the spot the platform gives, never over it. And the
    /// window asked puts away the menu it was asked from.
    #[tokio::test]
    async fn a_window_asks_for_another_which_opens_beside_it() {
        let mut rt = Runtime::new();
        let spot = Spot {
            at: iced::Point::new(144.0, 89.0),
            size: Size::new(1100.0, 720.0),
        };
        rt.script.borrow_mut().beside = Beside::At(spot);
        let mut app = blank_app();
        app.window_width = 1100.0;
        app.window_height = 720.0;
        app.show_app_menu = true;
        let first = rt.window(app);
        rt.send(Shell::Window(first, Message::Window(WindowMsg::NewWindow)));
        let second = rt.clew.focused.expect("the new window");
        assert!(second != first && rt.is_open(second) && rt.is_open(first));
        assert_eq!(
            rt.script.borrow().asked_beside,
            vec![(first, Size::new(1100.0, 720.0))],
            "asked of the window in front, at its size"
        );
        assert_eq!(rt.opened, vec![(second, Some(spot))]);
        assert!(!rt.clew.windows[&first].show_app_menu, "its menu stayed up");
        assert!(rt.clew.windows[&second].proj.project.is_none());
        // The menu bar's opens there too.
        rt.send(Shell::NewWindow);
        let third = rt.clew.focused.expect("the third window");
        assert_eq!(rt.opened.last(), Some(&(third, Some(spot))));
        assert_eq!(
            rt.script.borrow().asked_beside.last().map(|a| a.0),
            Some(second)
        );
    }

    /// Whatever comes of asking where a window goes — nowhere the window
    /// system can say (Wayland), or no answer at all, for a window iced
    /// does not have — the window opens, in the middle of its screen: an
    /// `App` in the shell with no window on screen would keep clew running
    /// unseen after every other window had closed.
    #[tokio::test]
    async fn a_window_opens_though_nothing_says_where() {
        for answer in [Beside::Unknown, Beside::Silent] {
            let mut rt = Runtime::new();
            rt.script.borrow_mut().beside = answer;
            let first = rt.window(blank_app());
            rt.send(Shell::Window(first, Message::Window(WindowMsg::NewWindow)));
            let second = rt.clew.focused.expect("the new window");
            assert!(second != first && rt.is_open(second));
            assert_eq!(rt.opened, vec![(second, None)]);
        }
    }

    /// Beside a window that fills its screen there is no room: the new one
    /// opens in the middle, at its own size, and nothing is asked. So does
    /// the first window, with none to open beside.
    #[tokio::test]
    async fn beside_a_window_that_fills_its_screen_one_opens_in_the_middle() {
        for (fullscreen, maximized) in [(true, false), (false, true)] {
            let mut rt = Runtime::new();
            rt.script.borrow_mut().beside = Beside::At(Spot {
                at: iced::Point::new(28.0, 28.0),
                size: Size::new(2000.0, 1200.0),
            });
            let mut app = blank_app();
            app.fullscreen = fullscreen;
            app.maximized = maximized;
            let first = rt.window(app);
            rt.send(Shell::NewWindow);
            let second = rt.clew.focused.expect("the new window");
            assert!(second != first);
            assert_eq!(rt.opened, vec![(second, None)]);
            assert!(rt.script.borrow().asked_beside.is_empty());
        }
        let mut rt = Runtime::new();
        rt.send(Shell::NewWindow);
        let only = rt.clew.focused.expect("the first window");
        assert_eq!(rt.opened, vec![(only, None)]);
        assert!(rt.script.borrow().asked_beside.is_empty());
    }

    /// A new window offers the folders opened before, as the window it was
    /// opened from does: they were read from their file at launch only, and
    /// a new window's welcome screen had none. And a folder taken off the
    /// list in one window is off it in every window.
    #[tokio::test]
    async fn every_window_offers_the_folders_opened_before() {
        let mut rt = Runtime::new();
        let (a, b) = (PathBuf::from("/code/a"), PathBuf::from("/code/b"));
        let mut app = blank_app();
        app.recent_folders = vec![a.clone(), b.clone()];
        let first = rt.window(app);
        rt.send(Shell::NewWindow);
        let second = rt.clew.focused.expect("the new window");
        assert_eq!(
            rt.clew.windows[&second].recent_folders,
            vec![a.clone(), b.clone()]
        );
        rt.send(Shell::Window(
            second,
            Message::Project(ProjectMsg::ForgetRecent(a.clone())),
        ));
        assert_eq!(rt.clew.windows[&second].recent_folders, vec![b.clone()]);
        assert_eq!(rt.clew.windows[&first].recent_folders, vec![b]);
    }

    /// A folder opened in one window is first among the folders every
    /// window offers.
    #[tokio::test]
    async fn a_folder_opened_in_one_window_is_offered_in_the_others() {
        let root = fixture_project("shell-recent-shared");
        let mut rt = Runtime::new();
        let first = rt.window(blank_app());
        let second = rt.window(blank_app());
        let app = rt.clew.windows.get_mut(&second).unwrap();
        app.scanning = true;
        app.pending_scan_root = Some(root.clone());
        let stamp = app.transport_stamp();
        rt.send(Shell::Window(
            second,
            Message::Project(ProjectMsg::ScanDone {
                stamp,
                result: crate::fs_scan::scan(root.clone()),
                report: Default::default(),
            }),
        ));
        assert!(rt.clew.windows[&second].proj.project.is_some());
        assert_eq!(rt.clew.windows[&second].recent_folders.first(), Some(&root));
        assert_eq!(rt.clew.windows[&first].recent_folders.first(), Some(&root));
    }

    /// A window with a folder open keeps it: another folder picked in it —
    /// in the dialog, from the folders opened before — opens in a window of
    /// its own, beside it. It took the first one's place, everything
    /// running for that one stopped, for want of a second window.
    #[tokio::test]
    async fn a_folder_picked_where_one_is_open_opens_in_a_window_of_its_own() {
        let (a, b) = (
            fixture_project("shell-own-window-a"),
            fixture_project("shell-own-window-b"),
        );
        let mut rt = Runtime::new();
        let first = window_on(&mut rt, &a);
        rt.clew.windows.get_mut(&first).unwrap().show_app_menu = true;
        rt.send(Shell::Window(
            first,
            Message::Project(ProjectMsg::FolderPicked(Some(b.clone()))),
        ));
        let second = rt.clew.focused.expect("the folder's window");
        assert!(second != first && rt.is_open(second) && rt.is_open(first));
        let kept = &rt.clew.windows[&first];
        assert_eq!(kept.proj.project.as_ref().map(|p| p.root.clone()), Some(a));
        assert!(kept.pending_consent.is_none() && !kept.scanning);
        assert!(!kept.show_app_menu, "the menu the pick came from stayed up");
        assert_eq!(opening(&rt, second), Some(b), "the new window opens it");
        assert_eq!(rt.clew.windows.len(), 2);
    }

    /// A window with nothing in it takes the folder picked in it, as ever.
    #[tokio::test]
    async fn an_empty_window_opens_the_folder_picked_in_it() {
        let (a, b) = (
            fixture_project("shell-empty-takes-a"),
            fixture_project("shell-empty-takes-b"),
        );
        let mut rt = Runtime::new();
        let _other = window_on(&mut rt, &a);
        let empty = rt.window(blank_app());
        rt.send(Shell::Window(
            empty,
            Message::Project(ProjectMsg::FolderPicked(Some(b.clone()))),
        ));
        assert_eq!(rt.clew.windows.len(), 2, "no window opened for it");
        assert!(rt.opened.is_empty());
        assert_eq!(opening(&rt, empty), Some(b));
    }

    /// One folder, one window: a folder open in a window already — or being
    /// opened there, its first open asked about — is not opened a second
    /// time. Its window comes forward, from a window with a folder of its
    /// own and from an empty one alike, and by any name that leads to it.
    #[tokio::test]
    async fn a_folder_open_in_a_window_brings_that_window_forward() {
        let (a, b, c) = (
            fixture_project("shell-forward-a"),
            fixture_project("shell-forward-b"),
            fixture_project("shell-forward-c"),
        );
        let mut rt = Runtime::new();
        let first = window_on(&mut rt, &a);
        let second = window_on(&mut rt, &b);
        let empty = rt.window(blank_app());
        for from in [second, empty] {
            rt.send(Shell::Window(
                from,
                Message::Project(ProjectMsg::FolderPicked(Some(a.clone()))),
            ));
            assert_eq!(
                rt.steps().last(),
                Some(&Step::Presented(first, Asker::User))
            );
        }
        assert_eq!(rt.clew.windows.len(), 3);
        assert!(rt.opened.is_empty(), "a window was opened for it");
        assert_eq!(
            rt.clew.windows[&second]
                .proj
                .project
                .as_ref()
                .map(|p| p.root.clone()),
            Some(b)
        );
        assert_eq!(
            opening(&rt, empty),
            None,
            "the empty window began to open it"
        );
        // By another name: a link to it.
        #[cfg(unix)]
        {
            let link = a.parent().unwrap().join("shell-forward-a-link");
            let _ = std::fs::remove_file(&link);
            std::os::unix::fs::symlink(&a, &link).unwrap();
            let before = rt.steps().len();
            rt.send(Shell::Window(
                empty,
                Message::Project(ProjectMsg::FolderPicked(Some(link.clone()))),
            ));
            assert_eq!(
                rt.steps()[before..],
                [Step::Presented(first, Asker::User)],
                "a link to an open folder is another folder"
            );
            assert_eq!(opening(&rt, empty), None);
            let _ = std::fs::remove_file(&link);
        }
        // Asked about and not open yet: the window asking comes forward.
        rt.send(Shell::Window(
            empty,
            Message::Project(ProjectMsg::FolderPicked(Some(c.clone()))),
        ));
        assert_eq!(opening(&rt, empty), Some(c.clone()));
        let before = rt.steps().len();
        rt.send(Shell::Window(
            second,
            Message::Project(ProjectMsg::FolderPicked(Some(c))),
        ));
        assert_eq!(rt.steps()[before..], [Step::Presented(empty, Asker::User)]);
        assert_eq!(rt.clew.windows.len(), 3);
        // Its own folder, picked in its own window: read again there.
        let before = rt.steps().len();
        rt.send(Shell::Window(
            first,
            Message::Project(ProjectMsg::FolderPicked(Some(a.clone()))),
        ));
        assert_eq!(rt.steps().len(), before, "it was brought forward to itself");
        assert_eq!(rt.clew.windows.len(), 3);
    }

    /// A window opened for a folder has nothing else to be there for: the
    /// folder refused at its first open, the window goes, and the one it
    /// was picked in is as it was. A window the user opened stays, with its
    /// welcome screen — and so does the last window, which closing would
    /// quit clew by.
    #[tokio::test]
    async fn a_window_opened_for_a_folder_goes_when_the_folder_is_refused() {
        let (a, b) = (
            fixture_project("shell-refused-a"),
            fixture_project("shell-refused-b"),
        );
        let mut rt = Runtime::new();
        let first = window_on(&mut rt, &a);
        rt.send(Shell::Window(
            first,
            Message::Project(ProjectMsg::FolderPicked(Some(b.clone()))),
        ));
        let second = rt.clew.focused.expect("the folder's window");
        let asked = rt.clew.windows[&second]
            .pending_consent
            .clone()
            .expect("its first open is asked about");
        rt.send(Shell::Window(
            second,
            Message::Project(ProjectMsg::ConsentDenied(asked)),
        ));
        assert!(!rt.is_open(second), "the refused folder's window stayed");
        assert!(rt.is_open(first));
        assert_eq!(rt.exits, 0);

        // Picked in an empty window the user opened: it stays.
        let empty = rt.window(blank_app());
        rt.send(Shell::Window(
            empty,
            Message::Project(ProjectMsg::FolderPicked(Some(b.clone()))),
        ));
        let asked = rt.clew.windows[&empty].pending_consent.clone().unwrap();
        rt.send(Shell::Window(
            empty,
            Message::Project(ProjectMsg::ConsentDenied(asked)),
        ));
        assert!(rt.is_open(empty) && rt.is_open(first));

        // The last window left: it stays too.
        rt.send(Shell::Window(
            first,
            Message::Project(ProjectMsg::FolderPicked(Some(b.clone()))),
        ));
        let third = rt.clew.focused.expect("the folder's window");
        assert!(third != first && third != empty);
        for other in [first, empty] {
            rt.send(Shell::Window(other, Message::Window(WindowMsg::Close)));
            assert!(!rt.is_open(other));
        }
        let asked = rt.clew.windows[&third].pending_consent.clone().unwrap();
        rt.send(Shell::Window(
            third,
            Message::Project(ProjectMsg::ConsentDenied(asked)),
        ));
        assert!(
            rt.is_open(third),
            "the last window closed, and clew with it"
        );
        assert_eq!(rt.exits, 0);
    }

    /// The folder that should have been opened, offered in the window of
    /// the one that was (a Lake project's root): it opens there, in that
    /// one's place — never beside it — and comes forward where it is open.
    #[tokio::test]
    async fn a_folder_opened_instead_takes_the_windows_place() {
        let (a, b) = (
            fixture_project("shell-instead-a"),
            fixture_project("shell-instead-b"),
        );
        let mut rt = Runtime::new();
        let first = window_on(&mut rt, &a);
        rt.send(Shell::Window(
            first,
            Message::Project(ProjectMsg::OpenInstead(b.clone())),
        ));
        assert_eq!(rt.clew.windows.len(), 1, "a window was opened for it");
        assert_eq!(opening(&rt, first), Some(b.clone()));
        let second = window_on(&mut rt, &a);
        let before = rt.steps().len();
        rt.send(Shell::Window(
            second,
            Message::Project(ProjectMsg::OpenInstead(b)),
        ));
        assert_eq!(rt.steps()[before..], [Step::Presented(first, Asker::User)]);
        assert_eq!(opening(&rt, second), None);
    }

    /// A folder of this machine picked in a window that is on another host
    /// opens in a window of its own: there the pick went nowhere.
    #[tokio::test]
    async fn a_local_folder_picked_on_another_host_opens_in_a_window_of_its_own() {
        let b = fixture_project("shell-remote-pick");
        let mut rt = Runtime::new();
        let (remote, _) = remote_app_with_unsent_edits("shell-remote-pick-host", 0);
        assert!(remote.connection.is_remote());
        let first = rt.window(remote);
        rt.send(Shell::Window(
            first,
            Message::Project(ProjectMsg::FolderPicked(Some(b.clone()))),
        ));
        let second = rt.clew.focused.expect("the folder's window");
        assert!(second != first && rt.is_open(second));
        assert!(!rt.clew.windows[&second].connection.is_remote());
        assert_eq!(opening(&rt, second), Some(b));
    }

    /// What is chosen for Clew is every window's: the code's text size, the
    /// View menu's switches, and whether explanations are kept fresh — read
    /// from the settings as a window was made, a window open already went
    /// on as it was, paying for passes the switch had been turned off for.
    #[tokio::test]
    async fn what_is_chosen_for_clew_is_every_windows() {
        let mut rt = Runtime::new();
        let first = rt.window(blank_app());
        let second = rt.window(blank_app());
        let before = rt.clew.windows[&second].shared();
        assert!(before.keep_fresh && !before.minimap);
        for message in [
            Message::Window(WindowMsg::ToggleMinimap),
            Message::Window(WindowMsg::ToggleIgnoredFiles),
            Message::Window(WindowMsg::ToggleIndentGuides),
            Message::Editor(EditorMsg::FontSizeDelta(3.0)),
            Message::Usage(crate::UsageMsg::KeepFresh(false)),
            Message::Usage(crate::UsageMsg::SuggestQuestions(false)),
            Message::Lsp(crate::LspMsg::ToggleInlayHints),
        ] {
            rt.send(Shell::Window(first, message));
        }
        let (one, other) = (
            rt.clew.windows[&first].shared(),
            rt.clew.windows[&second].shared(),
        );
        assert_eq!(one, other);
        assert!(other.minimap && other.indent_guides && !other.keep_fresh);
        assert!(other.ignored_files && !before.ignored_files);
        assert!(!other.suggest_questions && other.inlay_hints != before.inlay_hints);
        assert_eq!(other.font_size, before.font_size + 3.0);
        // And a window opened now has them as it opens.
        rt.send(Shell::NewWindow);
        let third = rt.clew.focused.expect("the new window");
        assert_eq!(rt.clew.windows[&third].shared(), one);
        // From any window, back again.
        rt.send(Shell::Window(
            third,
            Message::Window(WindowMsg::ToggleMinimap),
        ));
        assert!(!rt.clew.windows[&first].shared().minimap);
        assert!(!rt.clew.windows[&second].shared().minimap);
    }

    /// And on their voice settings: read from the file, a choice whose save
    /// failed was not the new window's, and its next voice change carried
    /// the file's back to every window.
    #[tokio::test]
    async fn a_new_window_joins_the_open_windows_voice_settings() {
        let mut rt = Runtime::new();
        let mut app = blank_app();
        app.voice.prefs.model = "tiny.en".into();
        app.voice.prefs.speed = 1.25;
        let first = rt.window(app);
        rt.send(Shell::NewWindow);
        let second = rt.clew.focused.expect("the new window");
        assert!(second != first);
        assert_eq!(
            rt.clew.windows[&second].voice.prefs,
            rt.clew.windows[&first].voice.prefs
        );
    }

    /// A plugin turned off, removed or installed in one window is every
    /// window's: the others read the list as they opened, and went on
    /// offering — and running — a plugin turned off in another.
    #[tokio::test]
    async fn a_plugin_turned_off_in_one_window_is_off_in_the_others() {
        let data = clew_core::testutil::TempDir::new("plugin-other-window");
        let _env = crate::app::tests::data_dir_override(data.path());
        clew_plugin::store::Store::update(data.path(), |store| {
            store.plugin.insert(
                "word-count".into(),
                crate::app::tests::installed_plugin(true).record,
            );
            Ok(())
        })
        .unwrap();
        let mut rt = Runtime::new();
        let mut stale = blank_app();
        stale.plugins.installed = vec![crate::app::tests::installed_plugin(true)];
        let first = rt.window(blank_app());
        let second = rt.window(stale);
        let enabled = |rt: &Runtime, window| {
            rt.clew.windows[&window]
                .plugins
                .get("word-count")
                .map(|p| p.record.enabled)
        };
        assert_eq!(enabled(&rt, second), Some(true));
        rt.send(Shell::Window(
            first,
            Message::Plugin(crate::app::plugins::PluginMsg::SetEnabled(
                "word-count".into(),
                false,
            )),
        ));
        rt.settle();
        assert_eq!(enabled(&rt, first), Some(false));
        assert_eq!(
            enabled(&rt, second),
            Some(false),
            "the other window kept it on"
        );
        // Removed there: gone here too.
        rt.send(Shell::Window(
            first,
            Message::Plugin(crate::app::plugins::PluginMsg::Remove("word-count".into())),
        ));
        rt.settle();
        assert_eq!(enabled(&rt, second), None, "the other window kept it");
    }

    /// The exit waits for the last window's teardown — every clew-server
    /// reaped, or the grace over — and a window opened meanwhile (New Window
    /// works from the menu with none open) keeps clew running.
    #[tokio::test]
    async fn a_window_opened_while_the_last_one_tears_down_keeps_clew_running() {
        let mut rt = Runtime::new();
        let reap = rt.hold_reap();
        let first = rt.window(blank_app());
        rt.send(Shell::CloseRequested(first));
        assert!(rt.asked().is_empty());
        assert!(!rt.open.contains(&first));
        assert_eq!(rt.exits, 0, "exited with a server still alive");

        rt.send(Shell::NewWindow);
        reap.send(()).unwrap();
        rt.settle();
        let second = rt.clew.focused.expect("the new window");
        assert!(rt.is_open(second));
        assert_eq!(rt.exits, 0, "clew exited under the new window");

        rt.send(Shell::CloseRequested(second));
        assert_eq!(rt.exits, 1);
    }

    /// iced draws in software a window made for a visual, which shows none
    /// of it: clew quits, every window torn down and closed, and starts
    /// again as it exits, presenting its windows directly — once, however
    /// many windows say so. Where the windows present directly, a window
    /// drawn in software is shown, and nothing happens.
    #[tokio::test]
    async fn a_window_made_for_a_visual_drawn_in_software_relaunches_clew() {
        let in_software =
            |id| Shell::Window(id, Message::Window(WindowMsg::SoftwareRenderer(true)));
        let relaunches = |rt: &Runtime| {
            rt.steps()
                .iter()
                .filter(|s| **s == Step::Relaunched)
                .count()
        };

        let mut rt = Runtime::new();
        let id = rt.window(blank_app());
        rt.send(in_software(id));
        assert!(rt.is_open(id));
        assert_eq!((rt.exits, relaunches(&rt)), (0, 0));

        let mut rt = Runtime::new();
        rt.script.borrow_mut().through_visual = true;
        let ids = [rt.window(blank_app()), rt.window(blank_app())];
        rt.deliver(in_software(ids[0]));
        rt.deliver(in_software(ids[1]));
        rt.settle();
        assert_eq!((rt.exits, relaunches(&rt)), (1, 1));
        let steps = rt.steps();
        let relaunched = steps.iter().position(|s| *s == Step::Relaunched).unwrap();
        for id in ids {
            let closed = steps.iter().position(|s| *s == Step::Closed(id));
            assert!(
                closed.is_some_and(|closed| closed < relaunched),
                "{id:?} not closed before the relaunch: {steps:?}"
            );
        }
    }

    /// An exit waits for the servers to be reaped — not less: exiting at
    /// once shut the runtime down under the servers' grace tasks, and each
    /// was SIGKILLed right after its EOF, before it could reap its language
    /// servers — and no longer than the grace, whatever is still alive.
    #[tokio::test]
    async fn a_quit_exits_once_the_servers_are_reaped_or_the_grace_is_over() {
        let mut rt = Runtime::new();
        let reap = rt.hold_reap();
        rt.window(blank_app());
        rt.send(Shell::Quit);
        tokio::time::sleep(Duration::from_millis(300)).await;
        rt.settle();
        assert_eq!(rt.exits, 0, "the quit exited with a server still alive");
        reap.send(()).unwrap();
        rt.settle();
        assert_eq!(rt.exits, 1, "no exit once the servers were reaped");

        let mut rt = Runtime::new();
        let _never = rt.hold_reap();
        rt.script.borrow_mut().grace = Some(Duration::from_millis(200));
        rt.window(blank_app());
        rt.send(Shell::Quit);
        assert_eq!(rt.exits, 0);
        tokio::time::sleep(Duration::from_millis(400)).await;
        rt.settle();
        assert_eq!(rt.exits, 1, "a server that never exits held the quit");
    }

    /// ⌘Q asks once, before anything is torn down, naming every window that
    /// holds edits no transport can take — and only those — in a sheet on
    /// the window the user is in. Cancel ends the quit: every window stays,
    /// with its edits and its work.
    #[tokio::test]
    async fn a_quit_asks_once_for_every_window_and_cancel_keeps_them_all() {
        let mut rt = Runtime::new();
        let (first, first_project) = remote_app_with_unsent_edits("shell-quit-cancel-a", 2);
        let (third, third_project) = remote_app_with_unsent_edits("shell-quit-cancel-c", 1);
        let ids = [rt.window(first), rt.window(blank_app()), rt.window(third)];
        rt.clew.focused = Some(ids[1]);
        let lives: Vec<_> = ids
            .iter()
            .map(|id| rt.clew.windows[id].debug_run_live.clone())
            .collect();
        let before: Vec<u64> = lives.iter().map(|l| l.load(Ordering::SeqCst)).collect();
        let torn_down = |rt: &Runtime| {
            lives
                .iter()
                .zip(&before)
                .any(|(live, before)| live.load(Ordering::SeqCst) != *before)
                || ids.iter().any(|id| !rt.is_open(*id))
        };

        rt.send(Shell::Quit);
        let asked = rt.asked();
        let [(on, question)] = asked.as_slice() else {
            panic!("one question: {asked:?}");
        };
        assert_eq!(*on, ids[1], "the sheet is on the window the user is in");
        assert_eq!(question.title, "3 changes are not saved to their hosts");
        assert!(
            question
                .message
                .contains(&format!("• 2 changes to notes in {first_project}"))
                && question
                    .message
                    .contains(&format!("• 1 change to notes in {third_project}")),
            "{}",
            question.message
        );
        assert_eq!((question.keep, question.lose), ("Cancel", "Quit Anyway"));
        assert!(!torn_down(&rt), "torn down before the answer");
        // ⌘Q again while it asks: its sheet is up already.
        rt.send(Shell::Quit);
        assert_eq!(rt.asked().len(), 1);

        rt.answer(0, false);
        assert!(!torn_down(&rt), "a cancelled quit tore windows down");
        assert_eq!(rt.exits, 0);
        assert!(
            rt.script.borrow().replies.is_empty(),
            "AppKit was answered a question it never asked"
        );
    }

    /// Quit Anyway tears every window down and closes it, at once — a window
    /// opened while the question was up included — then exits, once.
    #[tokio::test]
    async fn a_confirmed_quit_tears_every_window_down_and_exits() {
        let mut rt = Runtime::new();
        let (first, _) = remote_app_with_unsent_edits("shell-quit-confirm", 1);
        rt.window(first);
        let mut second = blank_app();
        second.debug.session = Some(running_session());
        second.bump_debug_run();
        let live = second.debug_run_live.clone();
        rt.window(second);
        let before = live.load(Ordering::SeqCst);

        rt.send(Shell::Quit);
        rt.send(Shell::NewWindow);
        assert_eq!(rt.open.len(), 3);
        assert_eq!(rt.asked().len(), 1);
        rt.answer(0, true);

        assert_ne!(
            live.load(Ordering::SeqCst),
            before,
            "a window's debug run outlived the quit"
        );
        assert!(rt.open.is_empty() && rt.clew.windows.is_empty());
        assert_eq!(rt.exits, 1);
    }

    /// A quit takes the place of the questions windows ask before they
    /// close: their sheets are ended, and then its one question, naming
    /// every window's edits, is begun on the window the user is in. It used
    /// to be queued behind that window's own sheet — answered Close Anyway,
    /// that one closed the window just as AppKit began the quit's sheet on
    /// it. A window asking while the quit's question is up has its sheet
    /// ended before the quit closes it: no window is closed under a sheet.
    #[tokio::test]
    async fn a_quit_takes_the_place_of_the_windows_questions_and_closes_none_under_one() {
        let mut rt = Runtime::new();
        let (first, _) = remote_app_with_unsent_edits("shell-requit-a", 1);
        let (second, _) = remote_app_with_unsent_edits("shell-requit-b", 1);
        let (first, second) = (rt.window(first), rt.window(second));
        rt.send(Shell::CloseRequested(first));
        rt.send(Shell::CloseRequested(second));
        rt.clew.focused = Some(first);
        rt.send(Shell::Quit);
        let asked = rt.asked();
        assert_eq!(asked.len(), 3);
        assert_eq!(asked[2].0, first, "the quit's sheet is not with the user");
        assert_eq!(asked[2].1.title, "2 changes are not saved to their hosts");
        let steps = rt.steps();
        let quit_begun = steps
            .iter()
            .position(|step| *step == Step::Asked(first, 2))
            .expect("the quit's sheet was never begun");
        for window in [first, second] {
            let ended = steps
                .iter()
                .position(|step| *step == Step::Dismissed(window));
            assert!(
                ended.is_some_and(|ended| ended < quit_begun),
                "a window's question stayed up beside the quit's: {steps:?}"
            );
        }
        assert!(rt.clew.closing.is_empty(), "the windows' questions stand");

        rt.send(Shell::CloseRequested(second));
        assert_eq!(rt.asked().len(), 4);
        assert_eq!(rt.asked()[3].0, second);
        rt.answer(2, true);
        let steps = rt.steps();
        let ended = steps
            .iter()
            .rposition(|step| *step == Step::Dismissed(second))
            .expect("its sheet was never ended");
        let closed = steps
            .iter()
            .position(|step| *step == Step::Closed(second))
            .expect("the quit left it open");
        assert!(ended < closed, "it was closed under its sheet: {steps:?}");
        assert!(rt.open.is_empty());
        assert_eq!(rt.exits, 1);
    }

    /// An edit made while the question is up — the menu still reaches the
    /// window — was not in it: the answer to lose the edits then asks again,
    /// naming it, rather than losing it unasked. For a window's question and
    /// for a quit's.
    #[tokio::test]
    async fn an_edit_made_while_asking_is_asked_about_before_it_is_lost() {
        let mut rt = Runtime::new();
        let (app, _) = remote_app_with_unsent_edits("shell-close-reask", 1);
        let window = rt.window(app);
        rt.send(Shell::CloseRequested(window));
        rt.send(remove_bookmark("b.rs", 2));
        rt.answer(0, true);
        let asked = rt.asked();
        assert_eq!(asked.len(), 2, "the new edit was lost unasked");
        assert_eq!(asked[1].1.title, "2 changes are not saved to the host");
        assert!(rt.is_open(window));
        rt.answer(1, true);
        assert!(!rt.open.contains(&window));
        assert_eq!(rt.exits, 1);

        let mut rt = Runtime::new();
        let (app, _) = remote_app_with_unsent_edits("shell-quit-reask", 1);
        let window = rt.window(app);
        rt.send(Shell::Quit);
        rt.send(remove_bookmark("b.rs", 2));
        rt.answer(0, true);
        let asked = rt.asked();
        assert_eq!(asked.len(), 2, "the new edit was lost unasked");
        assert_eq!(asked[1].1.title, "2 changes are not saved to the host");
        assert!(rt.is_open(window));
        rt.answer(1, true);
        assert!(rt.open.is_empty());
        assert_eq!(rt.exits, 1);
    }

    /// macOS's own quit — the Dock's Quit item, a log-out — is a quit whose
    /// outcome AppKit is told: Cancel keeps clew running, and AppKit hears
    /// so; once agreed, every window is torn down, and then AppKit ends the
    /// process, not iced. With nothing to ask, it goes the same way; and a
    /// window opened while it tears down keeps clew running, which AppKit
    /// hears too.
    #[tokio::test]
    async fn macos_asking_to_terminate_is_a_quit_answered_to_appkit() {
        let mut rt = Runtime::new();
        let (app, _) = remote_app_with_unsent_edits("shell-terminate", 1);
        let window = rt.window(app);
        rt.send(Shell::Terminate);
        assert_eq!(rt.asked().len(), 1);
        rt.answer(0, false);
        assert_eq!(rt.script.borrow().replies, [false]);
        assert!(rt.is_open(window));

        rt.send(Shell::Terminate);
        rt.answer(1, true);
        assert!(rt.open.is_empty() && rt.clew.windows.is_empty());
        assert_eq!(rt.script.borrow().replies, [false, true]);
        assert_eq!(rt.exits, 0, "iced exited under AppKit's own termination");

        // Asked while ⌘Q's question is up: that question's answer is AppKit's.
        let mut rt = Runtime::new();
        let (app, _) = remote_app_with_unsent_edits("shell-terminate-quit", 1);
        rt.window(app);
        rt.send(Shell::Quit);
        rt.send(Shell::Terminate);
        assert_eq!(rt.asked().len(), 1);
        rt.answer(0, false);
        assert_eq!(rt.script.borrow().replies, [false]);

        // Nothing to ask.
        let mut rt = Runtime::new();
        rt.window(blank_app());
        rt.send(Shell::Terminate);
        assert!(rt.asked().is_empty());
        assert_eq!(rt.script.borrow().replies, [true]);
        assert_eq!(rt.exits, 0);

        // A window opened while the windows tear down.
        let mut rt = Runtime::new();
        let reap = rt.hold_reap();
        rt.window(blank_app());
        rt.send(Shell::Terminate);
        rt.send(Shell::NewWindow);
        reap.send(()).unwrap();
        rt.settle();
        assert_eq!(rt.script.borrow().replies, [false]);
        assert_eq!(rt.open.len(), 1);
        assert_eq!(rt.exits, 0);
    }

    /// Sent is not saved: a transport that died without anyone noticing —
    /// SSH notices after about 45 s — takes the edits a closing window sends
    /// into a pipe that goes nowhere, and they went with the window, unasked
    /// and unreported. The close now waits for its host to confirm them, up
    /// to the grace, the window open and nothing torn down meanwhile; then
    /// asks about what is unconfirmed, as sent and not confirmed. Keep
    /// Window Open keeps it all, and a host that answers in time closes the
    /// window without a question.
    #[tokio::test]
    async fn a_close_waits_for_its_host_to_confirm_the_edits_and_asks_when_it_does_not() {
        let mut rt = Runtime::new();
        rt.script.borrow_mut().grace = Some(Duration::from_millis(100));
        let (app, project, _outbox) = remote_app_with_unanswered_edits("shell-unconfirmed", 2);
        let window = rt.window(app);
        let live = rt.clew.windows[&window].debug_run_live.clone();
        let before = live.load(Ordering::SeqCst);

        rt.send(Shell::CloseRequested(window));
        assert!(rt.asked().is_empty(), "asked before the host could answer");
        assert!(rt.is_open(window), "closed with its edits unconfirmed");
        assert_eq!(live.load(Ordering::SeqCst), before, "torn down meanwhile");
        let sent = rt.clew.windows[&window].unconfirmed_edits();
        assert_eq!(sent.map(|l| l.count), Some(2), "the close sent nothing");

        tokio::time::sleep(Duration::from_millis(300)).await;
        rt.settle();
        let asked = rt.asked();
        let [(on, question)] = asked.as_slice() else {
            panic!("one question: {asked:?}");
        };
        assert_eq!(*on, window);
        assert_eq!(question.title, "2 changes are not confirmed by the host");
        assert!(
            question.message.contains(&format!(
                "2 changes to notes in {project} were not confirmed by the host"
            )),
            "{}",
            question.message
        );
        assert_eq!(
            (question.keep, question.lose),
            ("Keep Window Open", "Close Anyway")
        );
        assert!(rt.is_open(window));
        rt.answer(0, false);
        assert!(rt.is_open(window), "Keep Window Open closed it");
        assert_eq!(live.load(Ordering::SeqCst), before);
        let kept = rt.clew.windows[&window].unconfirmed_edits();
        assert_eq!(kept.map(|l| l.count), Some(2), "the edits went");

        rt.send(Shell::CloseRequested(window));
        for answer in host_confirms(&rt.clew.windows[&window]) {
            rt.send(Shell::Window(window, answer));
        }
        assert_eq!(rt.asked().len(), 1, "asked about edits the host confirmed");
        assert!(!rt.open.contains(&window), "the confirmed window stayed");
        assert_ne!(live.load(Ordering::SeqCst), before);
        assert_eq!(rt.exits, 1);
    }

    /// A quit waits for the hosts the same way — every window open, nothing
    /// torn down — and asks about what they have not confirmed, in one
    /// question, once the grace is over.
    #[tokio::test]
    async fn a_quit_waits_for_the_hosts_to_confirm_the_edits_and_asks_when_they_do_not() {
        let mut rt = Runtime::new();
        rt.script.borrow_mut().grace = Some(Duration::from_millis(100));
        let (app, project, _outbox) = remote_app_with_unanswered_edits("shell-quit-unconfirmed", 1);
        let window = rt.window(app);
        rt.window(blank_app());
        rt.send(Shell::Quit);
        assert!(rt.asked().is_empty(), "asked before the host could answer");
        assert_eq!(rt.open.len(), 2, "quit with an edit unconfirmed");

        tokio::time::sleep(Duration::from_millis(300)).await;
        rt.settle();
        let asked = rt.asked();
        let [(_, question)] = asked.as_slice() else {
            panic!("one question: {asked:?}");
        };
        // The wait is over: nothing says it goes on under the question.
        assert_eq!(rt.clew.windows[&window].status, "");
        assert_eq!(question.title, "A change is not confirmed by the host");
        assert!(
            question.message.contains(&format!(
                "1 change to notes in {project} was not confirmed by the host"
            )),
            "{}",
            question.message
        );
        assert_eq!((question.keep, question.lose), ("Cancel", "Quit Anyway"));
        assert_eq!(rt.open.len(), 2);
        rt.answer(0, true);
        assert!(rt.open.is_empty());
        assert_eq!(rt.exits, 1);
    }

    /// A quit waits for every window's host, not only for the one that
    /// answered last; and a window whose edits its host confirmed stops
    /// saying it waits, while the other, whose host has not answered, still
    /// says so — as does one that begins to wait only now, an edit made in
    /// it meanwhile, which used to be waited for without a word. Once every
    /// host has answered, clew quits without a question.
    #[tokio::test]
    async fn a_quit_waits_for_every_windows_host_and_says_so_where_it_waits() {
        let mut rt = Runtime::new();
        rt.script.borrow_mut().grace = Some(Duration::from_secs(60));
        let (first, _, _first_outbox) = remote_app_with_unanswered_edits("shell-quit-two-a", 2);
        let (second, _, _second_outbox) = remote_app_with_unanswered_edits("shell-quit-two-b", 1);
        let (third, _, _third_outbox) = remote_app_with_unanswered_edits("shell-quit-two-c", 0);
        let a = rt.window(first);
        let b = rt.window(second);
        let c = rt.window(third);
        let status = |rt: &Runtime, id: window::Id| rt.clew.windows[&id].status.clone();
        let waits = |n: &str| format!("Waiting for the host to confirm {n} before quitting…");
        rt.send(Shell::Quit);
        assert_eq!(status(&rt, a), waits("2 changes"));
        assert_eq!(status(&rt, b), waits("1 change"));
        let c_said = status(&rt, c);
        assert!(!c_said.ends_with("before quitting…"), "{c_said}");
        let [one, other] = on_the_wire(&rt, a)[..] else {
            panic!("the quit sent the first window's edits");
        };
        host_answers(&mut rt, a, one, false);
        assert_eq!(status(&rt, a), waits("1 change"));
        host_answers(&mut rt, a, other, false);
        assert!(
            rt.asked().is_empty(),
            "asked while the other window's host could still answer"
        );
        assert_eq!(rt.open.len(), 3);
        assert_eq!(
            status(&rt, a),
            "",
            "a window whose edits were saved still said it waited"
        );
        assert_eq!(status(&rt, b), waits("1 change"));
        rt.send(Shell::Window(
            c,
            Message::Reading(ReadingMsg::LineNoteRemove {
                rel: "b.rs".into(),
                line: 2,
            }),
        ));
        assert_eq!(
            status(&rt, c),
            waits("1 change"),
            "waited for without a word"
        );
        for id in [b, c] {
            let [edit] = on_the_wire(&rt, id)[..] else {
                panic!("the quit sent the window's edit");
            };
            host_answers(&mut rt, id, edit, false);
        }
        assert!(rt.asked().is_empty());
        assert!(rt.open.is_empty());
        assert_eq!(rt.exits, 1);
    }

    /// What a window says while a quit waits of its edits not saved — a
    /// "— retrying" — stands: not written over as the wait goes on, nor as
    /// the window begins to wait again, and not taken back as its wait ends,
    /// while the edit is still not saved. It used to be replaced by the
    /// wait, and then cleared with it.
    #[tokio::test]
    async fn what_a_window_says_of_its_edits_not_saved_stands_while_a_quit_waits() {
        let mut rt = Runtime::new();
        rt.script.borrow_mut().grace = Some(Duration::from_secs(60));
        let (first, _, _first_outbox) = remote_app_with_unanswered_edits("shell-quit-said-a", 2);
        let (second, _, _second_outbox) = remote_app_with_unanswered_edits("shell-quit-said-b", 1);
        let a = rt.window(first);
        let b = rt.window(second);
        let status = |rt: &Runtime| rt.clew.windows[&a].status.clone();
        let not_saved = |rt: &Runtime| status(rt).contains("in .clew/bookmarks.json");
        rt.send(Shell::Quit);
        let [x, y] = on_the_wire(&rt, a)[..] else {
            panic!("the quit sent both edits");
        };
        host_answers(&mut rt, a, x, true);
        assert!(not_saved(&rt), "{}", status(&rt));
        rt.send(Shell::Window(a, Message::Noop));
        assert!(
            not_saved(&rt),
            "written over as the wait went on: {}",
            status(&rt)
        );
        host_answers(&mut rt, a, y, false);
        assert!(
            not_saved(&rt),
            "taken back as the wait ended: {}",
            status(&rt)
        );
        rt.send(Shell::Window(
            a,
            Message::Reading(ReadingMsg::LineNoteRemove {
                rel: "c.rs".into(),
                line: 3,
            }),
        ));
        assert!(
            not_saved(&rt),
            "written over as the window began to wait again: {}",
            status(&rt)
        );
        let [z] = on_the_wire(&rt, a)[..] else {
            panic!("the new edit goes past the failed one");
        };
        host_answers(&mut rt, a, z, false);
        assert!(
            not_saved(&rt),
            "taken back as the wait ended: {}",
            status(&rt)
        );
        let _ = b;
    }

    /// After Close Anyway, the waiting line counts the answers the close
    /// waits for — an edit made while it asked — not the agreed edit still
    /// on the wire, which nothing waits behind. It said "2 changes", and the
    /// window went with one of them still unanswered.
    #[tokio::test]
    async fn the_waiting_line_counts_only_what_the_close_waits_for() {
        let mut rt = Runtime::new();
        rt.script.borrow_mut().grace = Some(Duration::from_millis(100));
        let (app, _, _outbox) = remote_app_with_unanswered_edits("shell-waits-counted", 1);
        let window = rt.window(app);
        rt.send(Shell::CloseRequested(window));
        tokio::time::sleep(Duration::from_millis(300)).await;
        rt.settle();
        assert_eq!(rt.asked().len(), 1);
        rt.send(remove_bookmark("b.rs", 2));
        rt.answer(0, true);
        assert_eq!(on_the_wire(&rt, window).len(), 2);
        assert_eq!(
            rt.clew.windows[&window].status,
            "Waiting for the host to confirm 1 change before closing…"
        );
    }

    /// A close the quit takes over, whose window waits for nothing any more
    /// — its edit agreed to — stops saying it waits, while the quit waits
    /// for another window's host. It went on saying "Closing — waiting…".
    #[tokio::test]
    async fn a_close_a_quit_takes_over_stops_saying_it_waits() {
        let mut rt = Runtime::new();
        rt.script.borrow_mut().grace = Some(Duration::from_millis(100));
        let (first, _) = remote_app_with_unsent_edits("shell-taken-over-a", 1);
        let (second, _, _second_outbox) = remote_app_with_unanswered_edits("shell-taken-over-b", 1);
        let (third, _, _third_outbox) = remote_app_with_unanswered_edits("shell-taken-over-c", 0);
        let (a, b, c) = (rt.window(first), rt.window(second), rt.window(third));
        let status = |rt: &Runtime, id: window::Id| rt.clew.windows[&id].status.clone();
        rt.clew.focused = Some(a);
        rt.send(Shell::Quit);
        tokio::time::sleep(Duration::from_millis(300)).await;
        rt.settle();
        assert_eq!(rt.asked().len(), 1);
        rt.send(Shell::CloseRequested(b));
        assert!(
            status(&rt, b).starts_with("Waiting for the host to confirm"),
            "{}",
            status(&rt, b)
        );
        rt.send(Shell::Window(
            c,
            Message::Reading(ReadingMsg::LineNoteRemove {
                rel: "b.rs".into(),
                line: 2,
            }),
        ));
        rt.answer(0, true);
        assert!(rt.is_open(b));
        assert_eq!(
            status(&rt, b),
            "",
            "the close taken over still said it waited"
        );
        assert_eq!(
            status(&rt, c),
            "Waiting for the host to confirm 1 change before quitting…"
        );
    }

    /// A quit's question about edits a close begun under it has since
    /// saved is withdrawn, and the quit goes on: it stood over nothing
    /// unsaved, the window it asked about gone.
    #[tokio::test]
    async fn a_quit_question_a_close_under_it_answered_is_withdrawn() {
        let mut rt = Runtime::new();
        rt.script.borrow_mut().grace = Some(Duration::from_millis(100));
        let a = rt.window(blank_app());
        let (second, _, _outbox) = remote_app_with_unanswered_edits("shell-close-under-quit", 1);
        let b = rt.window(second);
        rt.clew.focused = Some(a);
        rt.send(Shell::Quit);
        tokio::time::sleep(Duration::from_millis(300)).await;
        rt.settle();
        let asked = rt.asked();
        let [(on, _)] = asked.as_slice() else {
            panic!("one question: {asked:?}");
        };
        assert_eq!(*on, a);
        rt.send(Shell::CloseRequested(b));
        for answer in host_confirms(&rt.clew.windows[&b]) {
            rt.send(Shell::Window(b, answer));
        }
        assert!(
            !rt.is_up(0),
            "the quit's question stood over nothing unsaved"
        );
        assert!(rt.open.is_empty());
        assert_eq!(rt.exits, 1);
    }

    /// An edit made while a close, or a quit, waits for its host goes at
    /// once where it may go past the edits on the wire — as the close's own
    /// sending sends one — and is waited for with them; the window goes once
    /// all are confirmed. Held for an answer, it went only with that one.
    #[tokio::test]
    async fn an_edit_made_while_a_close_waits_goes_at_once_and_is_waited_for() {
        for (tag, quit) in [("close", false), ("quit", true)] {
            let mut rt = Runtime::new();
            rt.script.borrow_mut().grace = Some(Duration::from_secs(60));
            let (app, _, _outbox) =
                remote_app_with_unanswered_edits(&format!("shell-wait-new-edit-{tag}"), 1);
            let window = rt.window(app);
            rt.send(if quit {
                Shell::Quit
            } else {
                Shell::CloseRequested(window)
            });
            assert_eq!(on_the_wire(&rt, window).len(), 1, "{tag}");
            rt.send(remove_bookmark("b.rs", 2));
            let sent = on_the_wire(&rt, window);
            assert_eq!(sent.len(), 2, "the new edit waited for an answer ({tag})");
            for edit in sent {
                host_answers(&mut rt, window, edit, false);
            }
            assert!(rt.asked().is_empty(), "{tag}");
            assert!(!rt.is_open(window), "{tag}");
        }
    }

    /// A close whose window holds edits for every reason — the transport
    /// took all but one, and the host answers none — costs one wait and one
    /// question, which says how many there are for each reason. It used to
    /// ask about the edit it could not send before it sent the rest, and
    /// then, after the wait, about the rest: two questions, and a second
    /// wait when the answer sent more. Closed anyway, the window goes at
    /// once.
    #[tokio::test]
    async fn a_close_asks_once_about_edits_not_saved_for_every_reason() {
        let mut rt = Runtime::new();
        rt.script.borrow_mut().grace = Some(Duration::from_millis(100));
        let (app, project, _outbox) = remote_app_with_unanswered_edits("shell-close-merged", 3);
        take_room(&app, 1);
        let window = rt.window(app);
        rt.send(Shell::Window(window, Message::Window(WindowMsg::Close)));
        assert!(rt.asked().is_empty(), "asked before the host could answer");

        tokio::time::sleep(Duration::from_millis(300)).await;
        rt.settle();
        let asked = rt.asked();
        let [(_, question)] = asked.as_slice() else {
            panic!("one question: {asked:?}");
        };
        assert_eq!(question.title, "3 changes are not saved to the host");
        assert_eq!(
            question.message,
            format!(
                "3 changes to notes in {project} are not saved to the host: 1 could not be \
                 sent and 2 were sent but not confirmed. If you close now, they may be lost."
            )
        );
        // Asked after the grace, of a close the user asked for in clew.
        assert!(rt.steps().contains(&Step::Presented(window, Asker::User)));
        rt.answer(0, true);
        assert_eq!(rt.asked().len(), 1, "asked twice");
        assert!(!rt.open.contains(&window), "waited again");
        assert_eq!(rt.exits, 1);
    }

    /// The Dock's Quit, or a log-out, while clew is hidden (⌘H) or the
    /// window is minimized: the sheet was begun where nobody saw it, the quit
    /// seemed to hang, and a log-out ended with macOS saying clew interrupted
    /// it. Every question now brings its window where the user sees it
    /// first — macOS's, ⌘Q's and a window's own — as far as who asked
    /// allows: macOS waits on the answer, ⌘Q is the user's in clew, and a
    /// close the OS asked for may come from anywhere.
    #[tokio::test]
    async fn every_question_brings_its_window_where_the_user_sees_it_first() {
        let mut rt = Runtime::new();
        let (app, _) = remote_app_with_unsent_edits("shell-present", 1);
        let window = rt.window(app);
        rt.send(Shell::Terminate);
        rt.answer(0, false);
        rt.send(Shell::Quit);
        rt.answer(1, false);
        rt.send(Shell::CloseRequested(window));
        let seen: Vec<Step> = rt
            .steps()
            .into_iter()
            .filter(|step| matches!(step, Step::Presented(..) | Step::Asked(..)))
            .collect();
        assert_eq!(
            seen,
            [
                Step::Presented(window, Asker::System),
                Step::Asked(window, 0),
                Step::Presented(window, Asker::User),
                Step::Asked(window, 1),
                Step::Presented(window, Asker::Outside),
                Step::Asked(window, 2),
            ]
        );
    }

    /// A window that closes another way while its question is up — the OS
    /// closed it — has the sheet ended first, like every window closed with
    /// one: AppKit is left none to show, or finish, on a window gone.
    #[tokio::test]
    async fn a_window_is_never_closed_under_its_question() {
        let mut rt = Runtime::new();
        let (app, _) = remote_app_with_unsent_edits("shell-closed-asking", 1);
        let window = rt.window(app);
        rt.send(Shell::CloseRequested(window));
        rt.send(Shell::Closed(window));
        let steps = rt.steps();
        let ended = steps
            .iter()
            .position(|step| *step == Step::Dismissed(window));
        let closed = steps.iter().position(|step| *step == Step::Closed(window));
        assert!(
            ended.is_some() && ended < closed,
            "closed under its sheet: {steps:?}"
        );
        assert_eq!(rt.exits, 1);
    }

    /// The requests of the edits window `id` has on the wire, oldest first.
    fn on_the_wire(rt: &Runtime, id: window::Id) -> Vec<u64> {
        rt.clew.windows[&id]
            .proj
            .remote_edits
            .iter()
            .filter_map(|edit| edit.request)
            .collect()
    }

    /// The host answers request `request` of window `id`: it saved the edit,
    /// or — `failed` — it could not.
    fn host_answers(rt: &mut Runtime, id: window::Id, request: u64, failed: bool) {
        let app = &rt.clew.windows[&id];
        let answer = if failed {
            host_fails_one(app, request, "database is locked")
        } else {
            host_confirms_one(app, request)
        };
        rt.send(Shell::Window(id, answer));
    }

    /// The host fails an edit a close sent while an edit after it is on the
    /// wire too, and saves that one. The failed edit used to be dropped at
    /// once, and the window then closed without asking — the edit gone with
    /// a status line nobody saw. The two removals change different
    /// bookmarks, so the failed one is kept to be tried again, and the close
    /// asks about it once nothing it sent is left unanswered.
    #[tokio::test]
    async fn an_edit_the_host_fails_while_a_close_waits_is_asked_about() {
        let mut rt = Runtime::new();
        let (app, project, _outbox) = remote_app_with_unanswered_edits("shell-failed-wait", 2);
        let window = rt.window(app);
        rt.send(Shell::CloseRequested(window));
        let [first, second] = on_the_wire(&rt, window)[..] else {
            panic!("the close sent both");
        };
        host_answers(&mut rt, window, first, true);
        host_answers(&mut rt, window, second, false);
        let asked = rt.asked();
        let [(on, question)] = asked.as_slice() else {
            panic!("closed without asking about the edit the host failed: {asked:?}");
        };
        assert_eq!(*on, window);
        assert_eq!(question.title, "A change is not saved to the host");
        assert_eq!(
            question.message,
            format!(
                "1 change to notes in {project} could not be saved by the host. If you close now, it will be lost."
            )
        );
        assert!(rt.is_open(window));
    }

    /// When both fail, both are counted — the question used to say one
    /// change could not be sent, the other dropped unmentioned, when both
    /// had been sent — and both are kept to be tried again.
    #[tokio::test]
    async fn edits_the_host_fails_are_all_counted_as_what_they_are() {
        let mut rt = Runtime::new();
        let (app, project, _outbox) = remote_app_with_unanswered_edits("shell-both-failed", 2);
        let window = rt.window(app);
        rt.send(Shell::CloseRequested(window));
        let [first, second] = on_the_wire(&rt, window)[..] else {
            panic!("the close sent both");
        };
        host_answers(&mut rt, window, first, true);
        host_answers(&mut rt, window, second, true);
        let asked = rt.asked();
        let [(_, question)] = asked.as_slice() else {
            panic!("one question: {asked:?}");
        };
        assert_eq!(question.title, "2 changes are not saved to the host");
        assert!(
            question.message.starts_with(&format!(
                "2 changes to notes in {project} could not be saved by the host."
            )),
            "{}",
            question.message
        );
        assert_eq!(rt.clew.windows[&window].proj.remote_edits.len(), 2);
    }

    /// A change the host refuses while a close waits is lost, and the close
    /// does not go unasked: its question names the change. Kept open, the
    /// window is in use again, and what is given up from then on is said on
    /// its status line: the next close names neither. The record of them
    /// used to be kept for as long as the window stayed open, growing with
    /// every change the host refused — a walkthrough's whole tour with each
    /// — and named in the next close's question what the status line had
    /// said.
    #[tokio::test]
    async fn a_change_given_up_while_a_close_waits_is_named_once_and_not_kept_after() {
        let mut rt = Runtime::new();
        let (app, project, _outbox) = remote_app_with_unanswered_edits("shell-lost-wait", 1);
        let window = rt.window(app);
        rt.send(Shell::CloseRequested(window));
        let [removal] = on_the_wire(&rt, window)[..] else {
            panic!("the close waits for the removal on the wire");
        };
        let refused = host_refuses_one(&rt.clew.windows[&window], removal);
        rt.send(Shell::Window(window, refused));
        let asked = rt.asked();
        let [(_, question)] = asked.as_slice() else {
            panic!("closed without naming the change it lost: {asked:?}");
        };
        assert_eq!(question.title, "A change is not saved to the host");
        assert_eq!(
            question.message,
            format!(
                "The host could not save the change to the note at a.rs:1 in {project}, so \
                 it is lost."
            )
        );
        rt.answer(0, false);
        assert!(rt.is_open(window));
        assert_eq!(rt.clew.windows[&window].proj.remote_edits_lost, None);

        // In use, the host refuses another: the status line says so.
        rt.send(remove_bookmark("b.rs", 2));
        let [removal] = on_the_wire(&rt, window)[..] else {
            panic!("the new removal went out");
        };
        let refused = host_refuses_one(&rt.clew.windows[&window], removal);
        rt.send(Shell::Window(window, refused));
        let status = &rt.clew.windows[&window].status;
        assert!(status.contains("the note at b.rs:2 is lost"), "{status}");
        assert_eq!(
            rt.clew.windows[&window].unsaved_edits(),
            None,
            "kept for the next question"
        );
        rt.send(Shell::CloseRequested(window));
        assert_eq!(rt.asked().len(), 1, "named again by the next close");
        assert!(!rt.open.contains(&window));
    }

    /// ⌘W and ⌘Q handled before the close's question is begun: the quit
    /// takes the close's place, and the close's question — withdrawn — is
    /// never begun. It used to be, after the quit had ended the window's
    /// sheets: a stale question whose answer nobody read, with the quit's
    /// queued behind it.
    #[tokio::test]
    async fn a_close_question_a_quit_took_the_place_of_is_never_begun() {
        let mut rt = Runtime::new();
        let (app, _) = remote_app_with_unsent_edits("shell-close-then-quit", 1);
        let window = rt.window(app);
        rt.deliver(Shell::CloseRequested(window));
        rt.deliver(Shell::Quit);
        rt.settle();
        let asked = rt.asked();
        let [(on, question)] = asked.as_slice() else {
            panic!("the close's question was begun as well: {asked:?}");
        };
        assert_eq!((*on, question.keep), (window, CANCEL_QUIT));
        assert!(
            !rt.steps()
                .contains(&Step::Presented(window, Asker::Outside))
        );
        rt.answer(0, true);
        assert_eq!(rt.exits, 1);
    }

    /// The window the quit's question is on closes another way — the OS
    /// closed it: the question goes with it, and is asked again on a window
    /// still there. Left standing, it held every later ⌘Q, and macOS's own
    /// quit, for good.
    #[tokio::test]
    async fn a_quit_whose_window_closes_asks_again_on_another() {
        let mut rt = Runtime::new();
        let (first, _) = remote_app_with_unsent_edits("shell-requit-a", 1);
        let (second, _) = remote_app_with_unsent_edits("shell-requit-b", 1);
        let (first, second) = (rt.window(first), rt.window(second));
        rt.clew.focused = Some(first);
        rt.send(Shell::Quit);
        assert_eq!(rt.asked().len(), 1);
        rt.open.remove(&first);
        rt.send(Shell::Closed(first));
        let asked = rt.asked();
        assert_eq!(asked.len(), 2, "the quit's question went with its window");
        assert_eq!(asked[1].0, second);
        assert_eq!(asked[1].1.title, "A change is not saved to the host");
        rt.answer(1, true);
        assert!(rt.open.is_empty());
        assert_eq!(rt.exits, 1);
    }

    /// A question about edits the host had not confirmed no longer stands
    /// once the host confirms them: it is withdrawn, its sheet ended, and
    /// the window goes — it used to stay up, and Keep then cancelled a close
    /// that could have gone.
    #[tokio::test]
    async fn a_question_the_host_answers_meanwhile_is_withdrawn() {
        let mut rt = Runtime::new();
        rt.script.borrow_mut().grace = Some(Duration::from_millis(100));
        let (app, _, _outbox) = remote_app_with_unanswered_edits("shell-withdrawn", 1);
        let window = rt.window(app);
        rt.send(Shell::CloseRequested(window));
        tokio::time::sleep(Duration::from_millis(300)).await;
        rt.settle();
        assert_eq!(rt.asked().len(), 1);
        // Asked after the grace, of a close the OS asked for.
        assert!(
            rt.steps()
                .contains(&Step::Presented(window, Asker::Outside))
        );
        for answer in host_confirms(&rt.clew.windows[&window]) {
            rt.send(Shell::Window(window, answer));
        }
        assert!(!rt.is_up(0), "the question stands");
        assert!(!rt.open.contains(&window), "the window stayed");
        assert_eq!(rt.exits, 1);
    }

    /// A question whose edits are saved has its sheet ended once: a message
    /// the window takes before that end is heard does not end the window's
    /// sheets again — a file picker begun meanwhile would have gone with
    /// them. A close's question, and a quit's.
    #[tokio::test]
    async fn a_withdrawn_question_has_its_sheet_ended_once() {
        for (tag, quit) in [("close", false), ("quit", true)] {
            let mut rt = Runtime::new();
            rt.script.borrow_mut().grace = Some(Duration::from_millis(100));
            let (app, _, _outbox) =
                remote_app_with_unanswered_edits(&format!("shell-ended-once-{tag}"), 1);
            let window = rt.window(app);
            rt.send(if quit {
                Shell::Quit
            } else {
                Shell::CloseRequested(window)
            });
            tokio::time::sleep(Duration::from_millis(300)).await;
            rt.settle();
            assert_eq!(rt.asked().len(), 1, "{tag}");
            for answer in host_confirms(&rt.clew.windows[&window]) {
                rt.deliver(Shell::Window(window, answer));
            }
            rt.deliver(Shell::Window(window, Message::Noop));
            rt.settle();
            let steps = rt.steps();
            let closed = steps
                .iter()
                .position(|step| *step == Step::Closed(window))
                .expect("the window goes");
            let ended = steps[..closed]
                .iter()
                .filter(|step| **step == Step::Dismissed(window))
                .count();
            assert_eq!(
                ended, 2,
                "the withdrawal's, and the close's own ({tag}): {steps:?}"
            );
        }
    }

    /// The user answers a question just as the host confirms the edits it
    /// is about: the click and the host's answer on their way at once, the
    /// host's taken first. The user's answer stands — Keep Window Open keeps
    /// the window. The host's answer used to withdraw the question as if
    /// nobody had answered it, and the window closed under the user's Keep.
    #[tokio::test]
    async fn an_answer_the_host_confirms_the_edits_after_stands() {
        let mut rt = Runtime::new();
        rt.script.borrow_mut().grace = Some(Duration::from_millis(100));
        let (app, _, _outbox) = remote_app_with_unanswered_edits("shell-keep-race", 1);
        let window = rt.window(app);
        rt.send(Shell::CloseRequested(window));
        tokio::time::sleep(Duration::from_millis(300)).await;
        rt.settle();
        assert_eq!(rt.asked().len(), 1);
        rt.click(0, false);
        for answer in host_confirms(&rt.clew.windows[&window]) {
            rt.deliver(Shell::Window(window, answer));
        }
        rt.settle();
        assert!(rt.is_open(window), "closed over Keep Window Open");
        assert_eq!(rt.exits, 0);
    }

    /// The same for a quit macOS asked for — a log-out: Cancel stands, and
    /// macOS is told clew stays. It used to be told clew could go.
    #[tokio::test]
    async fn a_cancel_the_host_confirms_the_edits_after_stands() {
        let mut rt = Runtime::new();
        rt.script.borrow_mut().grace = Some(Duration::from_millis(100));
        let (app, _, _outbox) = remote_app_with_unanswered_edits("shell-cancel-race", 1);
        let window = rt.window(app);
        rt.send(Shell::Terminate);
        tokio::time::sleep(Duration::from_millis(300)).await;
        rt.settle();
        assert_eq!(rt.asked().len(), 1);
        rt.click(0, false);
        for answer in host_confirms(&rt.clew.windows[&window]) {
            rt.deliver(Shell::Window(window, answer));
        }
        rt.settle();
        assert!(rt.is_open(window), "quit over Cancel");
        assert_eq!(
            rt.script.borrow().replies,
            [false],
            "macOS was told to go on"
        );
        assert_eq!(rt.exits, 0);
    }

    /// A log-out whose question's edits the host confirms while it is up,
    /// nobody having answered it, goes on as if it had been answered: the
    /// window goes, and macOS is told clew quits.
    #[tokio::test]
    async fn a_log_out_whose_edits_are_saved_while_it_asks_goes_on() {
        let mut rt = Runtime::new();
        rt.script.borrow_mut().grace = Some(Duration::from_millis(100));
        let (app, _, _outbox) = remote_app_with_unanswered_edits("shell-logout-saved", 1);
        let window = rt.window(app);
        rt.send(Shell::Terminate);
        tokio::time::sleep(Duration::from_millis(300)).await;
        rt.settle();
        assert_eq!(rt.asked().len(), 1);
        for answer in host_confirms(&rt.clew.windows[&window]) {
            rt.send(Shell::Window(window, answer));
        }
        assert!(!rt.open.contains(&window), "the window stayed");
        assert_eq!(rt.script.borrow().replies, [true], "macOS was told to wait");
    }

    /// Cancelled, a quit leaves its windows in use again, as Keep Window
    /// Open leaves one: a change its question named as lost is not kept to
    /// be named again, and what is given up from then on is said on the
    /// status line.
    #[tokio::test]
    async fn a_cancelled_quit_keeps_nothing_it_named() {
        let mut rt = Runtime::new();
        let (app, _, _outbox) = remote_app_with_unanswered_edits("shell-quit-cancel-lost", 1);
        let window = rt.window(app);
        rt.send(Shell::Quit);
        let [removal] = on_the_wire(&rt, window)[..] else {
            panic!("the quit waits for the removal on the wire");
        };
        let refused = host_refuses_one(&rt.clew.windows[&window], removal);
        rt.send(Shell::Window(window, refused));
        let asked = rt.asked();
        let [(_, question)] = asked.as_slice() else {
            panic!("{asked:?}");
        };
        assert!(
            question.message.contains("the note at a.rs:1"),
            "{}",
            question.message
        );
        rt.answer(0, false);
        assert!(rt.is_open(window));
        assert_eq!(rt.clew.windows[&window].proj.remote_edits_lost, None);
    }

    /// The quit an installed update asks for, cancelled over unsaved edits,
    /// leaves the window saying so — the update goes in only if clew quits
    /// within the helper's wait — not "Restarting…" while it goes on running.
    #[tokio::test]
    async fn a_cancelled_update_quit_says_the_update_waits() {
        let mut rt = Runtime::new();
        let (mut app, _, _outbox) = remote_app_with_unanswered_edits("shell-update-quit-cancel", 1);
        app.update.phase = crate::UpdatePhase::Installing;
        let window = rt.window(app);
        rt.send(Shell::Window(
            window,
            Message::Updater(UpdaterMsg::Installed(Ok(()))),
        ));
        let [removal] = on_the_wire(&rt, window)[..] else {
            panic!("the quit waits for the removal on the wire");
        };
        let refused = host_refuses_one(&rt.clew.windows[&window], removal);
        rt.send(Shell::Window(window, refused));
        assert_eq!(rt.asked().len(), 1);
        rt.answer(0, false);
        assert!(rt.is_open(window));
        let app = &rt.clew.windows[&window];
        assert!(app.status.starts_with("Clew stayed open"), "{}", app.status);
        assert!(
            matches!(app.update.phase, crate::UpdatePhase::Failed(_)),
            "{:?}",
            app.update.phase
        );
    }

    /// While a close, or a quit, waits for the host, the window says so on
    /// its status line — it is still open and working — counting what is
    /// left as the host answers. A failure the host reports meanwhile is
    /// said, not written over.
    #[tokio::test]
    async fn a_window_says_it_waits_for_its_host() {
        let mut rt = Runtime::new();
        rt.script.borrow_mut().grace = Some(Duration::from_millis(100));
        let (app, _, _outbox) = remote_app_with_unanswered_edits("shell-waiting", 3);
        let window = rt.window(app);
        let status = |rt: &Runtime| rt.clew.windows[&window].status.clone();
        rt.send(Shell::CloseRequested(window));
        assert_eq!(
            status(&rt),
            "Waiting for the host to confirm 3 changes before closing…"
        );
        let [first, second, _] = on_the_wire(&rt, window)[..] else {
            panic!("the close sent all three");
        };
        host_answers(&mut rt, window, first, false);
        assert_eq!(
            status(&rt),
            "Waiting for the host to confirm 2 changes before closing…"
        );
        host_answers(&mut rt, window, second, true);
        assert!(
            status(&rt).starts_with(
                "Could not save the change to the note at b.rs:2 in .clew/bookmarks.json"
            ),
            "{}",
            status(&rt)
        );
        // That line goes on saying the failure while the wait goes on; once
        // it is taken back, the wait is said again.
        rt.send(Shell::Window(window, Message::Noop));
        assert!(status(&rt).starts_with("Could not save"), "{}", status(&rt));
        rt.clew.windows.get_mut(&window).unwrap().status.clear();
        rt.send(Shell::Window(window, Message::Noop));
        assert_eq!(
            status(&rt),
            "Waiting for the host to confirm 1 change before closing…"
        );
        tokio::time::sleep(Duration::from_millis(300)).await;
        rt.settle();
        assert_eq!(rt.asked().len(), 1);
        rt.answer(0, false);
        // The wait is over: the next one says itself anew.
        assert!(rt.clew.windows[&window].waiting_said.is_none());

        // The quit sends again the edit the host failed — due in its flush,
        // and the edit on the wire after it removes another bookmark — and
        // waits for both.
        rt.send(Shell::Quit);
        assert_eq!(
            status(&rt),
            "Waiting for the host to confirm 2 changes before quitting…"
        );
    }

    /// What a window gives up while its own close goes on under a quit is
    /// named by that close once the quit is cancelled — asked for as the
    /// quit asked, or held while it waited. Cancelled with the quit, the
    /// record of it ended, and the window closed unasked.
    #[tokio::test]
    async fn an_edit_given_up_while_a_close_goes_on_under_a_cancelled_quit_is_named() {
        let lost = |rt: &Runtime, id: window::Id| {
            rt.asked()
                .iter()
                .any(|(on, q)| *on == id && q.message.contains("the note at a.rs:1"))
        };
        let refuse = |rt: &mut Runtime, id: window::Id| {
            let [edit] = on_the_wire(rt, id)[..] else {
                panic!("one edit on the wire");
            };
            let refused = host_refuses_one(&rt.clew.windows[&id], edit);
            rt.send(Shell::Window(id, refused));
        };

        // Asked for as the quit asked.
        let mut rt = Runtime::new();
        rt.script.borrow_mut().grace = Some(Duration::from_secs(60));
        let (first, _) = remote_app_with_unsent_edits("shell-cancel-keeps-a", 1);
        let (second, _, _outbox) = remote_app_with_unanswered_edits("shell-cancel-keeps-b", 0);
        let (a, b) = (rt.window(first), rt.window(second));
        rt.clew.focused = Some(a);
        rt.send(Shell::Quit);
        assert_eq!(rt.asked().len(), 1, "the quit asks on the first window");
        rt.send(Shell::Window(
            b,
            Message::Reading(ReadingMsg::LineNoteRemove {
                rel: "a.rs".into(),
                line: 1,
            }),
        ));
        rt.send(Shell::CloseRequested(b));
        rt.answer(0, false);
        refuse(&mut rt, b);
        assert!(rt.is_open(b), "closed unasked over the edit it gave up");
        assert!(lost(&rt, b), "{:?}", rt.asked());

        // Held while the quit waited.
        let mut rt = Runtime::new();
        rt.script.borrow_mut().grace = Some(Duration::from_millis(100));
        let (second, _, _outbox) = remote_app_with_unanswered_edits("shell-cancel-held-b", 1);
        let a = rt.window(blank_app());
        let b = rt.window(second);
        rt.clew.focused = Some(a);
        rt.send(Shell::Quit);
        rt.send(Shell::CloseRequested(b));
        tokio::time::sleep(Duration::from_millis(300)).await;
        rt.settle();
        assert_eq!(rt.asked().len(), 1, "the quit asks");
        refuse(&mut rt, b);
        rt.answer(0, false);
        assert!(rt.is_open(b), "closed unasked over the edit it gave up");
        let asked = rt.asked();
        assert_eq!(asked.len(), 2, "{asked:?}");
        assert!(lost(&rt, b), "{asked:?}");
    }

    /// A question stands while a given-up edit it names is not agreed to,
    /// whatever another question's answer: Keep Window Open on a window's
    /// own question under a quit's leaves the quit's up, and Cancel on the
    /// quit leaves the window's up. Each ended the record the other stood
    /// on: the other was withdrawn, and went on unanswered — clew quitting
    /// over the user's Keep, the window closing unasked.
    #[tokio::test]
    async fn a_question_stands_while_another_is_answered_over_the_same_given_up_edit() {
        for (tag, keep_window) in [("keep", true), ("cancel", false)] {
            let mut rt = Runtime::new();
            rt.script.borrow_mut().grace = Some(Duration::from_secs(60));
            let (second, _, _outbox) =
                remote_app_with_unanswered_edits(&format!("shell-two-questions-{tag}"), 1);
            let a = rt.window(blank_app());
            let b = rt.window(second);
            rt.clew.focused = Some(a);
            rt.send(Shell::Quit);
            let [edit] = on_the_wire(&rt, b)[..] else {
                panic!("the quit sent the edit");
            };
            let refused = host_refuses_one(&rt.clew.windows[&b], edit);
            rt.send(Shell::Window(b, refused));
            assert_eq!(rt.asked().len(), 1, "the quit asks about the edit given up");
            rt.send(Shell::CloseRequested(b));
            assert_eq!(rt.asked().len(), 2, "the window asks too");
            if keep_window {
                rt.answer(1, false);
                rt.send(Shell::Window(a, Message::Noop));
                assert!(rt.is_up(0), "the quit's question was withdrawn");
                assert!(rt.is_open(b));
                assert_eq!(rt.exits, 0, "clew quit over the user's Keep");
            } else {
                rt.answer(0, false);
                rt.send(Shell::Window(b, Message::Noop));
                assert!(rt.is_up(1), "the window's question was withdrawn");
                assert!(rt.is_open(b), "the window closed unasked");
            }
        }
    }

    /// Close Anyway on a window's own question under a quit's closes it,
    /// and the quit's question, about nothing unsaved any more, is withdrawn
    /// at once, and the quit goes on. It stood until some other message
    /// came.
    #[tokio::test]
    async fn a_close_anyway_under_a_quit_question_withdraws_it() {
        let mut rt = Runtime::new();
        rt.script.borrow_mut().grace = Some(Duration::from_millis(100));
        let (second, _, _outbox) = remote_app_with_unanswered_edits("shell-close-anyway-under", 1);
        let a = rt.window(blank_app());
        let b = rt.window(second);
        rt.clew.focused = Some(a);
        rt.send(Shell::Quit);
        tokio::time::sleep(Duration::from_millis(300)).await;
        rt.settle();
        assert_eq!(rt.asked().len(), 1, "the quit asks");
        rt.send(Shell::CloseRequested(b));
        tokio::time::sleep(Duration::from_millis(300)).await;
        rt.settle();
        assert_eq!(rt.asked().len(), 2, "the window asks");
        rt.answer(1, true);
        assert!(!rt.is_up(0), "the quit's question stood over nothing");
        assert!(rt.open.is_empty());
        assert_eq!(rt.exits, 1);
    }

    /// A quit's question over edits a window then saves through its own
    /// close, still under way, is withdrawn as they are saved, and the quit
    /// goes on. It stood until that window closed, or another window heard
    /// something — a log-out waiting on it.
    #[tokio::test]
    async fn a_quit_question_saved_through_a_close_still_under_way_is_withdrawn() {
        let mut rt = Runtime::new();
        rt.script.borrow_mut().grace = Some(Duration::from_millis(100));
        let (second, _, _outbox) = remote_app_with_unanswered_edits("shell-saved-under-close", 1);
        let a = rt.window(blank_app());
        let b = rt.window(second);
        rt.clew.focused = Some(a);
        rt.send(Shell::Quit);
        tokio::time::sleep(Duration::from_millis(300)).await;
        rt.settle();
        assert_eq!(rt.asked().len(), 1, "the quit asks about the first edit");
        // A second edit, made while it asks: it goes once the user agrees to
        // lose the first, and the quit asks again, about it.
        rt.send(Shell::Window(
            b,
            Message::Reading(ReadingMsg::LineNoteRemove {
                rel: "b.rs".into(),
                line: 2,
            }),
        ));
        rt.answer(0, true);
        tokio::time::sleep(Duration::from_millis(300)).await;
        rt.settle();
        assert_eq!(rt.asked().len(), 2, "the quit asks about the second edit");
        // The window's own close, under that question, waits for both.
        rt.send(Shell::CloseRequested(b));
        let [_, second_edit] = on_the_wire(&rt, b)[..] else {
            panic!("both edits on the wire");
        };
        host_answers(&mut rt, b, second_edit, false);
        assert!(
            !rt.is_up(1),
            "the quit's question stood over nothing unsaved"
        );
        assert!(rt.open.is_empty());
        assert_eq!(rt.exits, 1);
    }

    /// A close held while the quit waited, asked for again under the quit's
    /// question and answered Keep Window Open, is not asked for once more
    /// when the quit is cancelled: the user kept the window. Still held, it
    /// was — and with its edits saved meanwhile, it closed unasked.
    #[tokio::test]
    async fn a_window_kept_open_under_a_quit_stays_when_the_quit_is_cancelled() {
        let mut rt = Runtime::new();
        rt.script.borrow_mut().grace = Some(Duration::from_millis(100));
        let (second, _, _outbox) = remote_app_with_unanswered_edits("shell-kept-under-quit", 1);
        let a = rt.window(blank_app());
        let b = rt.window(second);
        rt.clew.focused = Some(a);
        rt.send(Shell::Quit);
        rt.send(Shell::CloseRequested(b));
        tokio::time::sleep(Duration::from_millis(300)).await;
        rt.settle();
        assert_eq!(rt.asked().len(), 1, "the quit asks");
        rt.send(Shell::CloseRequested(b));
        tokio::time::sleep(Duration::from_millis(300)).await;
        rt.settle();
        assert_eq!(rt.asked().len(), 2, "the window asks too");
        rt.answer(1, false);
        rt.answer(0, false);
        tokio::time::sleep(Duration::from_millis(300)).await;
        rt.settle();
        assert_eq!(rt.asked().len(), 2, "asked again after the user kept it");
        assert!(rt.is_open(b));
        assert!(
            !rt.clew.windows[&b].status.starts_with("Closing"),
            "{}",
            rt.clew.windows[&b].status
        );
    }

    /// A close a quit took over as it began closes as asked once the quit
    /// is cancelled, as one asked for while the quit went on does: it
    /// asks again. Dropped, the window stayed open — ⌘W then ⌘Q then Cancel
    /// left it, where ⌘Q then ⌘W then Cancel closed it.
    #[tokio::test]
    async fn a_close_a_quit_took_over_goes_on_when_the_quit_is_cancelled() {
        let mut rt = Runtime::new();
        let (app, _) = remote_app_with_unsent_edits("shell-taken-over-cancel", 1);
        let window = rt.window(app);
        rt.send(Shell::CloseRequested(window));
        assert_eq!(rt.asked().len(), 1, "the window asks");
        rt.send(Shell::Quit);
        let asked = rt.asked();
        assert_eq!(asked.len(), 2, "the quit asks in its place");
        rt.answer(1, false);
        let asked = rt.asked();
        assert_eq!(
            asked.len(),
            3,
            "the close taken over was dropped: {asked:?}"
        );
        assert_eq!(asked[2].0, window);
        assert!(rt.is_open(window));
    }

    /// A quit that takes over a close keeps what its user agreed to lose:
    /// the edit agreed to is not asked about again, and once the host
    /// confirms the rest, clew quits.
    #[tokio::test]
    async fn a_quit_keeps_what_the_close_it_takes_over_was_agreed_to_lose() {
        let mut rt = Runtime::new();
        rt.script.borrow_mut().grace = Some(Duration::from_millis(100));
        let (app, _, _outbox) = remote_app_with_unanswered_edits("shell-quit-agreed", 1);
        let window = rt.window(app);
        rt.send(Shell::CloseRequested(window));
        tokio::time::sleep(Duration::from_millis(300)).await;
        rt.settle();
        // A new edit, made while the question is up, is sent once it is
        // answered; the close waits for it, and ⌘Q takes the close over.
        rt.send(remove_bookmark("b.rs", 2));
        rt.answer(0, true);
        assert!(rt.is_open(window), "closed with the new edit unconfirmed");
        rt.send(Shell::Quit);
        let [_, new] = on_the_wire(&rt, window)[..] else {
            panic!("the new edit was sent");
        };
        host_answers(&mut rt, window, new, false);
        assert_eq!(rt.asked().len(), 1, "asked again about the edit agreed to");
        assert_eq!(rt.exits, 1);
    }

    /// A close asked for while a quit waits on the hosts is not dropped:
    /// the quit closes the window with the rest, and when it is cancelled,
    /// the window closes as asked.
    #[tokio::test]
    async fn a_close_asked_for_while_a_quit_waits_is_honoured_when_it_is_cancelled() {
        let mut rt = Runtime::new();
        rt.script.borrow_mut().grace = Some(Duration::from_millis(100));
        let (app, _, _outbox) = remote_app_with_unanswered_edits("shell-held-close", 1);
        let waiting = rt.window(app);
        let idle = rt.window(blank_app());
        rt.send(Shell::Quit);
        rt.send(Shell::CloseRequested(idle));
        assert!(rt.is_open(idle), "closed before the quit's outcome");
        tokio::time::sleep(Duration::from_millis(300)).await;
        rt.settle();
        assert_eq!(rt.asked().len(), 1);
        rt.answer(0, false);
        assert!(!rt.open.contains(&idle), "the close asked for was dropped");
        assert!(rt.is_open(waiting));
        assert_eq!(rt.exits, 0);
    }

    /// Every window's sheets are ended before it closes, whether or not
    /// clew asked anything on it: a file picker is a sheet on the window it
    /// was opened from, and a window closed under one left AppKit a sheet
    /// on a window that is gone.
    #[tokio::test]
    async fn a_window_with_nothing_to_ask_still_has_its_sheets_ended_as_it_closes() {
        let mut rt = Runtime::new();
        let window = rt.window(blank_app());
        rt.send(Shell::Window(window, Message::Window(WindowMsg::Close)));
        let steps = rt.steps();
        assert_eq!(steps, [Step::Dismissed(window), Step::Closed(window)]);
    }

    /// The file pickers — Open Folder, the Connect form's SSH key — are
    /// begun from the callback of the window they were opened from, as
    /// sheets on it: it is their parent, whose close ends them.
    #[tokio::test]
    async fn the_file_pickers_are_sheets_on_their_window() {
        let mut rt = Runtime::on(Box::new(Native), Rc::default());
        let window = rt.window(blank_app());
        rt.send(Shell::Window(
            window,
            Message::Project(crate::ProjectMsg::OpenFolderPressed),
        ));
        rt.send(Shell::Window(
            window,
            Message::Connect(crate::ConnectMsg::PickIdentity),
        ));
        assert_eq!(rt.callbacks, [window, window]);
    }

    fn running_session() -> DebugSession {
        DebugSession {
            client: None,
            status: DebugStatus::Running,
            exit_code: None,
            thread_id: None,
            frames: Vec::new(),
            scopes: Vec::new(),
            watches: Vec::new(),
            output: Vec::new(),
            current: None,
            program: PathBuf::from("/tmp/prog"),
            args: Vec::new(),
            cwd: PathBuf::from("/tmp"),
            addr: None,
            takes_input: false,
        }
    }

    /// Closing a window used to drop its `App` and nothing else, which left the
    /// debug run with no owner: the startup stream that holds the adapter
    /// process runs on the daemon's runtime, and the run counter it polls —
    /// the ONLY way to cancel it — was never moved, so the adapter and the
    /// debuggee ran on with no window left to stop them. The teardown must
    /// also stay window-scoped: another window's session is not this one's to
    /// end.
    /// A chord held with Ctrl or ⌘ types nothing into a focused field: on
    /// X11 winit gives Ctrl+= the text "=", and the search field took
    /// "a" to "a=0" as Ctrl+= and Ctrl+0 zoomed. AltGr — Ctrl+Alt on
    /// Windows — still types its character, and a plain or shifted key its.
    /// A shifted letter or symbol reaches the code view as the character it
    /// types — `G`, `$` — and a chord as its unmodified key, as shortcuts
    /// are spelled.
    #[test]
    fn a_key_is_routed_as_the_character_it_types() {
        use iced::keyboard::{Key, Modifiers};
        let press = |key: &str, typed: &str, modifiers| {
            let event = iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: Key::Character(key.into()),
                modified_key: Key::Character(typed.into()),
                physical_key: keyboard::key::Physical::Unidentified(
                    keyboard::key::NativeCode::Unidentified,
                ),
                location: keyboard::Location::Standard,
                modifiers,
                text: None,
                repeat: false,
            });
            match route(event, iced::event::Status::Ignored, window::Id::unique()) {
                Some(Shell::Window(_, Message::Editor(EditorMsg::KeyPressed(key, _)))) => key,
                _ => panic!("{key} was not routed as a key press"),
            }
        };
        assert_eq!(
            press("g", "G", Modifiers::SHIFT),
            Key::Character("G".into())
        );
        assert_eq!(
            press("4", "$", Modifiers::SHIFT),
            Key::Character("$".into())
        );
        assert_eq!(
            press("j", "j", Modifiers::empty()),
            Key::Character("j".into())
        );
        assert_eq!(
            press("f", "F", Modifiers::CTRL | Modifiers::SHIFT),
            Key::Character("f".into())
        );
        assert_eq!(press("p", "p", Modifiers::LOGO), Key::Character("p".into()));
        // Caps Lock on: a letter is still the one pressed; Shift's is not.
        assert_eq!(
            press("j", "J", Modifiers::empty()),
            Key::Character("j".into())
        );
        assert_eq!(
            press("g", "G", Modifiers::SHIFT),
            Key::Character("G".into())
        );
    }

    #[test]
    fn a_ctrl_or_command_chord_types_nothing() {
        use iced::keyboard::Modifiers;
        use iced_winit::conversion::typed_text;
        let text = |s: &str, m: Modifiers| typed_text(Some(s.into()), m).map(|t| t.to_string());
        assert_eq!(text("=", Modifiers::CTRL), None);
        assert_eq!(text("+", Modifiers::CTRL | Modifiers::SHIFT), None);
        assert_eq!(text("0", Modifiers::LOGO), None);
        assert_eq!(
            text("€", Modifiers::CTRL | Modifiers::ALT),
            Some("€".into())
        );
        assert_eq!(text("=", Modifiers::empty()), Some("=".into()));
        assert_eq!(text("+", Modifiers::SHIFT), Some("+".into()));
        assert_eq!(text("ø", Modifiers::ALT), Some("ø".into()));
    }

    #[test]
    fn closing_a_window_ends_its_debug_run_and_leaves_the_other_windows_alone() {
        let mut clew = test_clew();
        let (closing, staying) = (window::Id::unique(), window::Id::unique());
        for id in [closing, staying] {
            let mut app = blank_app();
            app.main_window = Some(id);
            app.debug.session = Some(running_session());
            app.bump_debug_run(); // as start_debug does: this run's identity
            clew.windows.insert(id, app);
        }
        clew.focused = Some(closing);
        // The live counters outlive their `App`s exactly as the startup
        // streams' clones do — that is what makes the bump observable here.
        let closing_live = clew.windows[&closing].debug_run_live.clone();
        let staying_live = clew.windows[&staying].debug_run_live.clone();
        let (before_closing, before_staying) = (
            closing_live.load(Ordering::SeqCst),
            staying_live.load(Ordering::SeqCst),
        );

        let _ = update(&mut clew, Shell::CloseRequested(closing));

        assert_ne!(
            closing_live.load(Ordering::SeqCst),
            before_closing,
            "the closed window's startup stream was never told to cancel"
        );
        assert_eq!(
            staying_live.load(Ordering::SeqCst),
            before_staying,
            "closing one window must not cancel another window's debug run"
        );
        assert!(
            clew.windows[&staying].debug.session.is_some(),
            "the surviving window's session was torn down with its neighbour"
        );
        assert!(!clew.windows.contains_key(&closing));
        assert_eq!(clew.focused, Some(staying));

        // A window that closed without asking (the OS closed it) is torn
        // down all the same, once it is gone.
        let _ = update(&mut clew, Shell::Closed(staying));
        assert_ne!(
            staying_live.load(Ordering::SeqCst),
            before_staying,
            "a window closed unasked kept its debug run"
        );
        assert!(clew.windows.is_empty());
    }

    /// ⌘Q reached AppKit's `terminate:`, which exits the process from inside
    /// `-[NSApplication run]`. No window was ever asked to close, so no window
    /// emitted `Closed`, so the teardown above ran for *nobody* — every debug
    /// adapter and every debuggee they launched was abandoned, in every window,
    /// on the way users most often quit. A quit has to be that same teardown,
    /// once per window.
    #[test]
    fn quitting_ends_every_windows_debug_run() {
        let mut clew = test_clew();
        let ids = [window::Id::unique(), window::Id::unique()];
        for id in ids {
            let mut app = blank_app();
            app.main_window = Some(id);
            app.debug.session = Some(running_session());
            app.bump_debug_run();
            clew.windows.insert(id, app);
        }
        clew.focused = Some(ids[0]);
        // As in the close test: the counters are what the startup streams hold,
        // so they are what makes the cancellation observable.
        let live: Vec<_> = ids
            .iter()
            .map(|id| clew.windows[id].debug_run_live.clone())
            .collect();
        let before: Vec<u64> = live.iter().map(|l| l.load(Ordering::SeqCst)).collect();

        for app in clew.windows.values_mut() {
            app.pending_scan_root = Some(std::path::PathBuf::from("/p"));
            assert!(app.wants_server());
        }

        let _ = update(&mut clew, Shell::Quit);

        // Each window is gone, and its subscription with it: its clew-server
        // sees EOF and gets its grace (which the exit waits for), and none
        // is restarted.
        assert!(clew.windows.is_empty(), "a quitting window was kept");
        for (i, counter) in live.iter().enumerate() {
            assert_ne!(
                counter.load(Ordering::SeqCst),
                before[i],
                "window {i}'s startup stream was never told to cancel, so its \
                 adapter and debuggee outlive the app"
            );
        }
    }

    /// A window can close just as the update download it started finishes:
    /// closing aborts the download, but its result is already on its way, so
    /// the finished DMG arrives for a window that no longer exists and the
    /// message is dropped. Dropping the message used to mean stranding a whole
    /// release image in a per-attempt directory that nothing else ever visits —
    /// not the install path, not the next launch, and (since the destination
    /// moved off the temp dir) not a reboot either.
    #[test]
    fn a_download_that_outlives_its_window_does_not_outlive_the_process() {
        let mut clew = test_clew();
        let root = test_dir("orphan-dl");
        let dir = crate::updater::create_private_dir(&root, crate::updater::DOWNLOAD_PREFIX)
            .expect("a download directory");
        let dmg = dir.join("Clew-9.9.9.dmg");
        std::fs::write(&dmg, b"image").unwrap();

        let _ = update(
            &mut clew,
            Shell::Window(
                window::Id::unique(),
                Message::Updater(UpdaterMsg::Downloaded {
                    generation: 0,
                    result: Ok(dmg),
                }),
            ),
        );

        assert!(
            !dir.exists(),
            "the bytes of a download nobody can install any more were left behind"
        );
    }

    /// A window that closes mid-download takes the download with it. iced
    /// keeps draining a closed window's streams, so the transfer used to run
    /// to its end — up to two hours on a slow link — only for the image to be
    /// thrown away on arrival. Closing aborts it: the transfer stops, the
    /// attempt's directory goes, and the run delivers nothing. The abort is
    /// the closing window's alone: another window's download runs on.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn closing_a_window_stops_its_update_download_and_no_other() {
        use crate::UpdatePhase;
        use crate::app::tests::run_task_async;
        use crate::updater::testing::{download_dirs, eventually, stalling_host};
        use std::time::Duration;
        let root = test_dir("close-dl");
        let _env = data_dir_override(&root);
        let (url, served) = stalling_host(2);
        let version = clew_core::update::Version::parse("9.9.9").unwrap();
        let mut clew = test_clew();
        let (closing, staying) = (window::Id::unique(), window::Id::unique());
        let mut runs = HashMap::new();
        let mut dirs: HashMap<window::Id, PathBuf> = HashMap::new();
        // One at a time, so each window's attempt directory is known.
        for id in [closing, staying] {
            let mut app = blank_app();
            app.main_window = Some(id);
            let task = app.start_update_download(url.clone(), version);
            clew.windows.insert(id, app);
            runs.insert(id, tokio::spawn(run_task_async(task)));
            served
                .recv_timeout(Duration::from_secs(10))
                .expect("the download never started");
            let new: Vec<PathBuf> = download_dirs(&root)
                .into_iter()
                .filter(|d| !dirs.values().any(|known| known == d))
                .collect();
            assert_eq!(new.len(), 1, "{new:?}");
            dirs.insert(id, new[0].clone());
        }
        clew.focused = Some(closing);

        let _ = update(&mut clew, Shell::Closed(closing));

        eventually("the closed window's download kept running", || {
            !dirs[&closing].exists()
        })
        .await;
        let closed_run = runs.remove(&closing).unwrap();
        let delivered = tokio::time::timeout(Duration::from_secs(5), closed_run)
            .await
            .expect("the closed window's download task kept running")
            .unwrap();
        assert!(
            !delivered
                .iter()
                .any(|m| matches!(m, Message::Updater(UpdaterMsg::Downloaded { .. }))),
            "{delivered:?}"
        );
        // The other window's download was not touched.
        let other = clew.windows.get_mut(&staying).unwrap();
        assert_eq!(other.update.phase, UpdatePhase::Downloading);
        assert!(
            other
                .update
                .download
                .as_ref()
                .is_some_and(|d| !d.is_aborted()),
            "closing one window aborted another's download"
        );
        assert!(dirs[&staying].exists());
        assert!(!runs[&staying].is_finished());

        // Stop it too, so nothing outlives the test.
        other.abort_update_download();
        let _ = tokio::time::timeout(Duration::from_secs(5), runs.remove(&staying).unwrap()).await;
        eventually("the other window's download never stopped", || {
            !dirs[&staying].exists()
        })
        .await;
    }

    fn key(c: &str) -> keyboard::Key {
        keyboard::Key::Character(c.into())
    }

    /// The finding: `listen_with` forwarded every KeyPressed, including the
    /// ones a focused text field had already consumed, so typing "git" into
    /// the search box ran `g` `i` = Go to Implementation behind it, and `j`,
    /// `za`, `G` moved and folded the code view.
    #[test]
    fn keys_a_text_field_consumed_do_not_reach_the_window() {
        use iced::event::Status::{Captured, Ignored};
        use keyboard::Modifiers;
        let none = Modifiers::empty();
        for c in ["j", "g", "i", "z", "a", "G", "0", "$"] {
            assert!(!forward_key(&key(c), none, Captured), "typed {c:?}");
            assert!(forward_key(&key(c), none, Ignored), "unfocused {c:?}");
        }
        // Esc closes overlays even from inside their own input.
        let esc = keyboard::Key::Named(keyboard::key::Named::Escape);
        assert!(forward_key(&esc, none, Captured));
        // ⌘-shortcuts keep working from inside a field…
        for c in ["p", "t", "f", "l", "d", "="] {
            assert!(forward_key(&key(c), Modifiers::COMMAND, Captured), "⌘{c}");
        }
        // …but not the field's own editing and motion chords.
        for c in ["c", "x", "v", "a", "z"] {
            assert!(!forward_key(&key(c), Modifiers::COMMAND, Captured), "⌘{c}");
        }
        let left = keyboard::Key::Named(keyboard::key::Named::ArrowLeft);
        assert!(
            !forward_key(&left, Modifiers::ALT, Captured),
            "⌥← is word motion in the field, not Back"
        );
        assert!(!forward_key(&left, Modifiers::COMMAND, Captured));
        assert!(
            forward_key(&left, Modifiers::ALT, Ignored),
            "with no field focused ⌥← is still Back"
        );
        // ⌃ is not ⌘ on macOS, so ⌃P stays in the field; elsewhere Ctrl IS the
        // command key (`Modifiers::command`), and Ctrl+P is what ⌘P is there.
        assert_eq!(
            forward_key(&key("p"), Modifiers::CTRL, Captured),
            !cfg!(target_os = "macos")
        );
    }

    /// The router applies that rule to real events and leaves the rest alone.
    #[test]
    fn the_router_drops_only_consumed_key_presses() {
        let id = window::Id::unique();
        let press = |c: &str| {
            iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: key(c),
                modified_key: key(c),
                physical_key: keyboard::key::Physical::Unidentified(
                    keyboard::key::NativeCode::Unidentified,
                ),
                location: keyboard::Location::Standard,
                modifiers: keyboard::Modifiers::empty(),
                text: Some(c.into()),
                repeat: false,
            })
        };
        assert!(route(press("j"), iced::event::Status::Captured, id).is_none());
        // A held Enter's repeats are not routed: only its first press is.
        let enter = |repeat: bool| {
            iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Enter),
                modified_key: keyboard::Key::Named(keyboard::key::Named::Enter),
                physical_key: keyboard::key::Physical::Unidentified(
                    keyboard::key::NativeCode::Unidentified,
                ),
                location: keyboard::Location::Standard,
                modifiers: keyboard::Modifiers::empty(),
                text: None,
                repeat,
            })
        };
        assert!(route(enter(false), iced::event::Status::Ignored, id).is_some());
        assert!(route(enter(true), iced::event::Status::Ignored, id).is_none());
        assert!(matches!(
            route(press("j"), iced::event::Status::Ignored, id),
            Some(Shell::Window(w, Message::Editor(EditorMsg::KeyPressed(..)))) if w == id
        ));
        // Window lifecycle is routed whatever the capture status.
        assert!(matches!(
            route(
                iced::Event::Window(iced::window::Event::Closed),
                iced::event::Status::Captured,
                id
            ),
            Some(Shell::Closed(w)) if w == id
        ));
        // A close the OS asks for is a request, which the shell decides on.
        assert!(matches!(
            route(
                iced::Event::Window(iced::window::Event::CloseRequested),
                iced::event::Status::Ignored,
                id
            ),
            Some(Shell::CloseRequested(w)) if w == id
        ));
        // Focus and moves are the window's own view's to tell, ahead of
        // the events after them (`ui::placed::watch_overlays`): not routed
        // here too, after them.
        for event in [
            iced::window::Event::Moved(iced::Point::new(10.0, 20.0)),
            iced::window::Event::Rescaled(2.0),
            iced::window::Event::Focused,
            iced::window::Event::Unfocused,
        ] {
            assert!(route(iced::Event::Window(event), iced::event::Status::Ignored, id).is_none());
        }
        assert!(
            !crate::window_settings().exit_on_close_request,
            "iced would close the window itself, unasked"
        );
    }

    /// A voice model chosen in one window is every window's: the others
    /// listened for the old one, and saving a voice setting of their own
    /// wrote it back over the choice.
    #[test]
    fn a_voice_setting_in_one_window_reaches_every_window() {
        // The choice is kept in config.toml: a private directory.
        let data = test_dir("shell-voice");
        std::fs::create_dir_all(&data).unwrap();
        let _env = data_dir_override(&data);
        let mut clew = test_clew();
        let (acting, other) = (window::Id::unique(), window::Id::unique());
        for id in [acting, other] {
            let mut app = blank_app();
            app.main_window = Some(id);
            clew.windows.insert(id, app);
        }
        let _ = update(
            &mut clew,
            Shell::Window(
                acting,
                Message::Voice(crate::app::voice::VoiceMsg::PickModel("tiny.en")),
            ),
        );
        assert_eq!(clew.windows[&acting].voice.prefs.model, "tiny.en");
        assert_eq!(clew.windows[&other].voice.prefs.model, "tiny.en");
        // The other window's own change keeps the choice.
        let _ = update(
            &mut clew,
            Shell::Window(
                other,
                Message::Voice(crate::app::voice::VoiceMsg::SetSpeed(1.25)),
            ),
        );
        let kept = crate::app::voice::VoicePrefs::load();
        assert_eq!(kept.model, "tiny.en");
        assert_eq!(kept.speed, 1.25);
        assert_eq!(clew.windows[&acting].voice.prefs.speed, 1.25);
    }

    /// A window whose `App` is gone — closing, and on screen for a frame or
    /// two more — is cleared to nothing: iced's dark theme stood in for its
    /// own there, and every window flashed dark as it closed. One still
    /// open is cleared to its theme's background, as before.
    #[test]
    fn a_closing_window_is_cleared_to_nothing() {
        let mut clew = test_clew();
        let (stays, goes) = (window::Id::unique(), window::Id::unique());
        for id in [stays, goes] {
            let mut app = blank_app();
            app.main_window = Some(id);
            clew.windows.insert(id, app);
        }
        let cleared_to = |clew: &Clew, id| style(clew, &theme(clew, id)).background_color;
        let own = cleared_to(&clew, goes);
        let _ = clew.close_window(goes);
        assert!(!clew.windows.contains_key(&goes));
        let gone = cleared_to(&clew, goes);
        if cfg!(target_os = "windows") {
            // An opaque surface cannot be cleared away: its own background,
            // not another theme's.
            assert_eq!(gone, own);
        } else {
            assert_eq!(gone, iced::Color::TRANSPARENT);
        }
        // What it was written in stays the theme's: nothing is drawn in it.
        assert_eq!(
            theme(&clew, goes).palette().text,
            theme(&clew, stays).palette().text
        );
        if !cfg!(all(unix, not(target_os = "macos"))) {
            assert_eq!(cleared_to(&clew, stays), own, "an open window's own");
            assert!(own.a > 0.99, "{own:?}");
        }
    }

    /// Waiting for "Hey, Clew" follows the setting into every window — the
    /// one that waits stops when another turns it off — and, the waiting
    /// window closed, another window waits instead.
    #[test]
    fn waiting_for_hey_clew_follows_every_window() {
        use crate::app::voice::VoiceMsg;
        let _turn = crate::app::wake::TEST_TURN
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let data = test_dir("shell-wake");
        let _ = std::fs::remove_dir_all(&data);
        std::fs::create_dir_all(&data).unwrap();
        let _env = data_dir_override(&data);
        let mut clew = test_clew();
        let (waits, other) = (window::Id::unique(), window::Id::unique());
        for id in [waits, other] {
            let mut app = blank_app();
            app.main_window = Some(id);
            let store = clew_voice::models::Store::new(data.join("voice"));
            crate::app::wake::testing::ready(&mut app, store);
            app.voice.prefs.wake = false;
            clew.windows.insert(id, app);
        }
        let _ = update(
            &mut clew,
            Shell::Window(waits, Message::Voice(VoiceMsg::SetWake(true))),
        );
        assert!(clew.windows[&waits].voice.wake.is_waiting());
        assert!(clew.windows[&other].voice.prefs.wake);
        assert!(!clew.windows[&other].voice.wake.is_waiting(), "one waits");
        // Turned off in the other window: the one waiting stops.
        let _ = update(
            &mut clew,
            Shell::Window(other, Message::Voice(VoiceMsg::SetWake(false))),
        );
        assert!(!clew.windows[&waits].voice.prefs.wake);
        assert!(!clew.windows[&waits].voice.wake.is_waiting());
        // On again, from the other window: that one waits; closed, the
        // first waits instead.
        let _ = update(
            &mut clew,
            Shell::Window(other, Message::Voice(VoiceMsg::SetWake(true))),
        );
        assert!(clew.windows[&other].voice.wake.is_waiting());
        assert!(!clew.windows[&waits].voice.wake.is_waiting());
        // The window in front waits: the one called is the one looked at —
        // with the microphone that waited, not one opened anew.
        use crate::app::wake::testing::OPENED;
        let focus = |id| Shell::Window(id, Message::Window(WindowMsg::FocusChanged(true)));
        let opened = OPENED.load(Ordering::Relaxed);
        let _ = update(&mut clew, focus(waits));
        assert!(clew.windows[&waits].voice.wake.is_waiting());
        assert!(!clew.windows[&other].voice.wake.is_waiting());
        assert_eq!(OPENED.load(Ordering::Relaxed), opened, "moved, not opened");
        // A window listening: none waits — two would hear what is said next.
        clew.windows.get_mut(&other).unwrap().voice.mic_on = true;
        let _ = update(&mut clew, focus(other));
        assert!(!clew.windows[&waits].voice.wake.is_waiting());
        let _ = update(&mut clew, focus(waits));
        assert!(
            !clew.windows[&waits].voice.wake.is_waiting(),
            "not while one listens"
        );
        clew.windows.get_mut(&other).unwrap().voice.mic_on = false;
        let _ = update(&mut clew, focus(other));
        assert!(clew.windows[&other].voice.wake.is_waiting());
        // Waiting left behind the window in front — gone back to it after
        // listening there — follows to the front at the next message.
        clew.focused = Some(waits);
        let opened = OPENED.load(Ordering::Relaxed);
        let _ = update(&mut clew, Shell::Window(other, Message::Noop));
        assert!(clew.windows[&waits].voice.wake.is_waiting());
        assert!(!clew.windows[&other].voice.wake.is_waiting());
        assert_eq!(OPENED.load(Ordering::Relaxed), opened, "moved, not opened");
        clew.focused = Some(other);
        let _ = update(&mut clew, focus(other));
        assert!(clew.windows[&other].voice.wake.is_waiting());
        // A window in front that cannot wait — its waiting failed — takes
        // nothing from the one that does.
        clew.windows.get_mut(&waits).unwrap().voice.wake.failed = Some("broken".into());
        let _ = update(&mut clew, focus(waits));
        assert!(clew.windows[&other].voice.wake.is_waiting());
        assert!(!clew.windows[&waits].voice.wake.is_waiting());
        clew.windows.get_mut(&waits).unwrap().voice.wake.failed = None;
        // Closed, the window in front waits instead, with its microphone.
        let opened = OPENED.load(Ordering::Relaxed);
        clew.focused = Some(waits);
        let _ = clew.close_window(other);
        assert!(clew.windows[&waits].voice.wake.is_waiting());
        assert_eq!(OPENED.load(Ordering::Relaxed), opened, "handed over");
        // Quitting, nothing is handed on.
        let last = window::Id::unique();
        let mut app = blank_app();
        app.main_window = Some(last);
        crate::app::wake::testing::ready(
            &mut app,
            clew_voice::models::Store::new(data.join("voice")),
        );
        clew.windows.insert(last, app);
        let _ = update(&mut clew, focus(last));
        assert!(clew.windows[&last].voice.wake.is_waiting());
        clew.terminating = true;
        let _ = clew.close_window(last);
        assert!(!clew.windows[&waits].voice.wake.is_waiting());
        clew.windows.get_mut(&waits).unwrap().stop_waiting();
    }

    /// A rebind in one window used to change that window alone: the others
    /// kept dispatching the old chord until reopened. The shell now hands the
    /// new bindings to every window.
    #[test]
    fn a_rebind_in_one_window_reaches_every_window() {
        use crate::keymap::{Action, Chord};
        // The capture persists the binding to config.toml: point that at a
        // private directory, never the user's.
        let data = test_dir("shell-keymap");
        std::fs::create_dir_all(&data).unwrap();
        let _env = data_dir_override(&data);
        let mut clew = test_clew();
        let (acting, other) = (window::Id::unique(), window::Id::unique());
        for id in [acting, other] {
            let mut app = blank_app();
            app.main_window = Some(id);
            clew.windows.insert(id, app);
        }
        // What a successful capture does to the acting window's copy; driven
        // through a real message so the shell sees it across an update.
        clew.windows.get_mut(&acting).unwrap().rebinding =
            Some(crate::keymap::Rebind::Action(Action::GotoLine));
        let _ = update(
            &mut clew,
            Shell::Window(
                acting,
                Message::Editor(EditorMsg::KeyPressed(
                    key("g"),
                    keyboard::Modifiers::COMMAND,
                )),
            ),
        );
        let acting_chord = clew.windows[&acting].keymap.chord(Action::GotoLine);
        assert_eq!(acting_chord, Chord::cmd('g'), "the capture itself happened");
        assert_eq!(
            clew.windows[&other].keymap.chord(Action::GotoLine),
            Chord::cmd('g'),
            "the other window still fires the old chord"
        );
        assert_eq!(
            clew.windows[&other].keymap.action_for(&Chord::cmd('l')),
            None,
            "the old chord must stop firing everywhere"
        );
    }

    /// An installed update quits the app, and that quit is ⌘Q's: every
    /// window's teardown. The installing window used to exit on its own and
    /// leave the other windows' debug adapters and debuggees running.
    #[test]
    fn an_installed_update_quits_through_every_windows_teardown() {
        let mut clew = test_clew();
        let ids = [window::Id::unique(), window::Id::unique()];
        for id in ids {
            let mut app = blank_app();
            app.main_window = Some(id);
            app.debug.session = Some(running_session());
            app.bump_debug_run();
            clew.windows.insert(id, app);
        }
        let live: Vec<_> = ids
            .iter()
            .map(|id| clew.windows[id].debug_run_live.clone())
            .collect();
        let before: Vec<u64> = live.iter().map(|l| l.load(Ordering::SeqCst)).collect();

        let _ = update(
            &mut clew,
            Shell::Window(ids[0], Message::Updater(UpdaterMsg::Installed(Ok(())))),
        );

        for (i, counter) in live.iter().enumerate() {
            assert_ne!(
                counter.load(Ordering::SeqCst),
                before[i],
                "window {i}'s debug run survived the update's quit"
            );
        }
    }
}
