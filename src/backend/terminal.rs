//! A terminal's session: a shell in a pseudo-terminal of its own, and the
//! screen it writes on. The emulation is `alacritty_terminal`'s — the grid,
//! the escape codes, the scrollback — and so is the thread that reads and
//! writes the pseudo-terminal; this is the seam between it and the window:
//! what a session is started with, what it tells the window ([`Told`]), and
//! what the window sends it (keys, a new size).

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{Config, Osc52, Term};
use alacritty_terminal::tty;
use alacritty_terminal::vte::ansi::Rgb;
use iced::futures::channel::mpsc;

/// The screen a session's shell writes on, as the emulator keeps it.
pub type Screen = Term<Listener>;

/// A session's screen, shared by the window and the emulator's thread.
///
/// To hold it ([`SharedScreen::lock`]) is to hold the emulator's turn at it
/// too. That thread reads what the shell wrote before it has the screen,
/// tries for the screen without waiting, and where the screen is not free
/// reads again. On Linux a shell that has ended by then makes the second
/// read an error, and what the first read is dropped with it: the last
/// lines a program wrote were never drawn, when the window happened to be
/// reading the screen as they came. With the turn taken first, the thread
/// waits before it reads anything, and finds the screen free once it has.
#[derive(Clone)]
pub struct SharedScreen(Arc<FairMutex<Screen>>);

impl SharedScreen {
    /// The screen, held until what is returned is dropped.
    pub fn lock(&self) -> impl std::ops::DerefMut<Target = Screen> {
        let turn = self.0.lease();
        Held {
            screen: self.0.lock_unfair(),
            _turn: turn,
        }
    }
}

/// A screen held with the turn at it. The screen is let go of first, the
/// turn after it: the fields are dropped in this order.
struct Held<S, T> {
    screen: S,
    _turn: T,
}

impl<S: std::ops::Deref<Target = Screen>, T> std::ops::Deref for Held<S, T> {
    type Target = Screen;

    fn deref(&self) -> &Screen {
        &self.screen
    }
}

impl<S: std::ops::DerefMut<Target = Screen>, T> std::ops::DerefMut for Held<S, T> {
    fn deref_mut(&mut self) -> &mut Screen {
        &mut self.screen
    }
}

/// Lines a terminal keeps above its screen.
const SCROLLBACK: usize = 10_000;

/// A screen's size: its cells, and one cell's size in pixels (what a
/// program that draws pictures asks for).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
    pub cell_w: u16,
    pub cell_h: u16,
}

impl Size {
    /// The size a terminal starts at, until its view has been laid out.
    pub const START: Size = Size {
        cols: 80,
        rows: 24,
        cell_w: 8,
        cell_h: 17,
    };

    fn window(self) -> WindowSize {
        WindowSize {
            num_lines: self.rows,
            num_cols: self.cols,
            cell_width: self.cell_w,
            cell_height: self.cell_h,
        }
    }
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.rows as usize
    }

    fn screen_lines(&self) -> usize {
        self.rows as usize
    }

    fn columns(&self) -> usize {
        self.cols as usize
    }
}

/// What a program asked of a colour: the escape code that answers it, given
/// the colour.
pub type ColourAnswer = Arc<dyn Fn(Rgb) -> String + Sync + Send + 'static>;

/// What a session tells the window.
#[derive(Clone)]
pub enum Told {
    /// Its screen changed. One at a time: no other is sent until the window
    /// has seen this one ([`Session::seen`]), however fast the shell writes.
    Changed,
    /// The title its shell gave it, or took back.
    Title(Option<String>),
    /// A program asked what colour `index` is (the emulator's index: 0 to
    /// 255, then the text's and the ground's): the window's theme knows.
    ColourAsked { index: usize, answer: ColourAnswer },
    /// Its shell has ended, on the status given where it left one. Told
    /// once what it wrote last is on the screen.
    Ended(Option<i32>),
}

impl std::fmt::Debug for Told {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Told::Changed => write!(f, "Changed"),
            Told::Title(title) => write!(f, "Title({title:?})"),
            Told::ColourAsked { index, .. } => write!(f, "ColourAsked({index})"),
            Told::Ended(code) => write!(f, "Ended({code:?})"),
        }
    }
}

/// The emulator's side of the seam: what it and its thread report goes to
/// the window, or straight back to the shell where the answer is the
/// emulator's own.
#[derive(Clone)]
pub struct Listener {
    told: mpsc::UnboundedSender<Told>,
    /// A [`Told::Changed`] is on its way and not yet seen.
    dirty: Arc<AtomicBool>,
    ended: Arc<AtomicBool>,
    /// What the shell ended on, kept until its end is told.
    code: Arc<Mutex<Option<i32>>>,
    /// The way to the shell, once its thread is up.
    to_shell: Arc<OnceLock<EventLoopSender>>,
    size: Arc<Mutex<WindowSize>>,
    /// With no shell: what would have been written to one.
    #[cfg(test)]
    written: Arc<Mutex<Vec<u8>>>,
    /// How the shell ended, in the system's words: its status, or the
    /// signal it died of, which [`Told::Ended`] does not carry.
    #[cfg(all(test, unix))]
    left: Arc<Mutex<Option<String>>>,
    /// Something was typed after the shell's thread had gone.
    #[cfg(all(test, unix))]
    unread: Arc<AtomicBool>,
}

impl Listener {
    fn write(&self, bytes: Cow<'static, [u8]>) {
        if bytes.is_empty() {
            return;
        }
        #[cfg(test)]
        self.written
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend_from_slice(&bytes);
        if let Some(to_shell) = self.to_shell.get() {
            let sent = to_shell.send(Msg::Input(bytes));
            #[cfg(all(test, unix))]
            if sent.is_err() {
                self.unread.store(true, Ordering::SeqCst);
            }
            let _ = sent;
        }
    }

    fn tell(&self, told: Told) {
        let _ = self.told.unbounded_send(told);
    }
}

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        match event {
            Event::Wakeup => {
                if !self.dirty.swap(true, Ordering::SeqCst) {
                    self.tell(Told::Changed);
                }
            }
            Event::Title(title) => self.tell(Told::Title(Some(title))),
            Event::ResetTitle => self.tell(Told::Title(None)),
            // The emulator's own answers to what a program asked of it:
            // where the cursor is, what it is.
            Event::PtyWrite(text) => self.write(text.into_bytes().into()),
            Event::TextAreaSizeRequest(answer) => {
                let size = *self.size.lock().unwrap_or_else(PoisonError::into_inner);
                self.write(answer(size).into_bytes().into());
            }
            Event::ColorRequest(index, answer) => self.tell(Told::ColourAsked { index, answer }),
            // What it ended on is kept for its end, which is told once
            // what it wrote last is on the screen: `Exit` comes after the
            // last of that is read.
            Event::ChildExit(status) => {
                #[cfg(all(test, unix))]
                {
                    *self.left.lock().unwrap_or_else(PoisonError::into_inner) =
                        Some(status.to_string());
                }
                *self.code.lock().unwrap_or_else(PoisonError::into_inner) = status.code();
            }
            Event::Exit => {
                if !self.ended.swap(true, Ordering::SeqCst) {
                    let code = *self.code.lock().unwrap_or_else(PoisonError::into_inner);
                    self.tell(Told::Ended(code));
                }
            }
            // A program is not given the clipboard (see `Osc52::Disabled`),
            // and the bell is not rung.
            Event::ClipboardStore(..)
            | Event::ClipboardLoad(..)
            | Event::Bell
            | Event::MouseCursorDirty
            | Event::CursorBlinkingChange => {}
        }
    }
}

/// What a session's shell is, and where it starts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Start {
    /// The program and its arguments; `None` for the user's own shell, as a
    /// terminal of the system starts it.
    pub program: Option<(String, Vec<String>)>,
    /// The folder it starts in.
    pub cwd: Option<PathBuf>,
}

/// One terminal: its screen, and the way to its shell. Dropped, its shell
/// is told to go (SIGHUP, as a closed terminal window tells it).
pub struct Session {
    pub screen: SharedScreen,
    listener: Listener,
}

impl Session {
    /// Start `start`'s shell in a pseudo-terminal `size` large. With it,
    /// what the session tells the window as it goes.
    pub fn start(
        start: Start,
        size: Size,
    ) -> std::io::Result<(Session, mpsc::UnboundedReceiver<Told>)> {
        let (session, told) = Session::unstarted(size);
        // On Windows the options have a field more: the rest are its own.
        #[allow(clippy::needless_update)]
        let options = tty::Options {
            shell: start
                .program
                .map(|(program, args)| tty::Shell::new(program, args)),
            working_directory: start.cwd,
            drain_on_exit: true,
            // What the emulator is, to the programs run in it: xterm's
            // codes, in 24-bit colour.
            env: [("TERM", "xterm-256color"), ("COLORTERM", "truecolor")]
                .into_iter()
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect(),
            ..Default::default()
        };
        let pty = tty::new(&options, size.window(), 0)?;
        let event_loop = EventLoop::new(
            session.screen.0.clone(),
            session.listener.clone(),
            pty,
            options.drain_on_exit,
            false,
        )?;
        let _ = session.listener.to_shell.set(event_loop.channel());
        // Its thread ends with the shell, or when the session is dropped;
        // the pseudo-terminal is closed there, off the window's thread.
        drop(event_loop.spawn());
        Ok((session, told))
    }

    /// A session with no shell: a screen, written on only by `feed`.
    fn unstarted(size: Size) -> (Session, mpsc::UnboundedReceiver<Told>) {
        let (tx, told) = mpsc::unbounded();
        let listener = Listener {
            told: tx,
            dirty: Arc::new(AtomicBool::new(false)),
            ended: Arc::new(AtomicBool::new(false)),
            code: Arc::default(),
            to_shell: Arc::new(OnceLock::new()),
            size: Arc::new(Mutex::new(size.window())),
            #[cfg(test)]
            written: Arc::default(),
            #[cfg(all(test, unix))]
            left: Arc::default(),
            #[cfg(all(test, unix))]
            unread: Arc::default(),
        };
        let config = Config {
            scrolling_history: SCROLLBACK,
            // A program run in the terminal — one on another machine, over
            // ssh — is given neither what was copied nor the say over it.
            osc52: Osc52::Disabled,
            ..Config::default()
        };
        let screen = SharedScreen(Arc::new(FairMutex::new(Term::new(
            config,
            &size,
            listener.clone(),
        ))));
        (Session { screen, listener }, told)
    }

    /// Send `bytes` to the shell, as typed.
    pub fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        self.listener.write(bytes.into());
    }

    /// The screen is `size` large now: the emulator's grid, and the
    /// pseudo-terminal the shell reads its size from.
    pub fn resize(&self, size: Size) {
        if self.size() == size {
            return;
        }
        *self
            .listener
            .size
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = size.window();
        self.screen.lock().resize(size);
        if let Some(to_shell) = self.listener.to_shell.get() {
            let _ = to_shell.send(Msg::Resize(size.window()));
        }
    }

    pub fn size(&self) -> Size {
        let size = *self
            .listener
            .size
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        Size {
            cols: size.num_cols,
            rows: size.num_lines,
            cell_w: size.cell_width,
            cell_h: size.cell_height,
        }
    }

    /// The window has seen the change it was told of: the next is told.
    pub fn seen(&self) {
        self.listener.dirty.store(false, Ordering::SeqCst);
    }

    /// Whether its shell has ended.
    pub fn ended(&self) -> bool {
        self.listener.ended.load(Ordering::SeqCst)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(to_shell) = self.listener.to_shell.get() {
            let _ = to_shell.send(Msg::Shutdown);
        }
    }
}

#[cfg(test)]
impl Session {
    /// A session with no shell, for what is drawn and typed to be tested
    /// without one: its screen written by [`Session::feed`], what is typed
    /// kept for [`Session::written`].
    pub fn detached(size: Size) -> (Session, mpsc::UnboundedReceiver<Told>) {
        Session::unstarted(size)
    }

    /// What a session has come to, for a wait that ran out to say: whether
    /// its shell's end was told and how the shell ended, whether what was
    /// typed found the shell's thread gone, and its screen. Words typed to
    /// a shell were twice never read on Linux (0.6.2's checks), with nothing
    /// to tell a shell that died from a thread that stopped or from words
    /// lost on the way: this tells them apart.
    #[cfg(unix)]
    pub fn state(&self) -> String {
        let left = self
            .listener
            .left
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        format!(
            "end told: {}, shell ended on: {}, typed with no thread to read it: {}, screen: {:?}",
            self.ended(),
            left.as_deref().unwrap_or("nothing"),
            self.listener.unread.load(Ordering::SeqCst),
            self.text(),
        )
    }

    /// Write `bytes` on the screen, as a shell's output.
    pub fn feed(&self, bytes: &[u8]) {
        let mut parser: alacritty_terminal::vte::ansi::Processor =
            alacritty_terminal::vte::ansi::Processor::new();
        parser.advance(&mut *self.screen.lock(), bytes);
    }

    /// What was sent to the shell so far, and is forgotten once read.
    pub fn written(&self) -> Vec<u8> {
        std::mem::take(
            &mut *self
                .listener
                .written
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        )
    }

    /// The screen's lines, as text, without what trails them.
    pub fn text(&self) -> String {
        let screen = self.screen.lock();
        let mut lines: Vec<String> = vec![String::new(); screen.screen_lines()];
        for cell in screen.grid().display_iter() {
            if let Some(line) = lines.get_mut(cell.point.line.0.max(0) as usize) {
                line.push(cell.c);
            }
        }
        let lines: Vec<&str> = lines.iter().map(|line| line.trim_end()).collect();
        lines.join("\n").trim_end().to_string()
    }
}

/// The emulator's errors, printed: its thread ends on one (a read, a write
/// or a poll that failed) with a line to the log and nothing told, and with
/// no logger that line is said to no one. Under a test it is printed with
/// the test's own output, to be read when the test fails.
#[cfg(all(test, unix))]
pub(crate) fn hear_the_emulator() {
    struct Printed;
    impl log::Log for Printed {
        fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
            metadata.level() <= log::Level::Error
        }

        fn log(&self, record: &log::Record<'_>) {
            if self.enabled(record.metadata()) {
                eprintln!("[{}] {}", record.target(), record.args());
            }
        }

        fn flush(&self) {}
    }
    static PRINTED: Printed = Printed;
    // Set once for the process: a second call finds it set.
    if log::set_logger(&PRINTED).is_ok() {
        log::set_max_level(log::LevelFilter::Error);
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// Wait, at most ten seconds, for `met`.
    fn wait_for(what: &str, mut met: impl FnMut() -> bool) {
        let until = Instant::now() + Duration::from_secs(10);
        while !met() {
            assert!(Instant::now() < until, "waited ten seconds for {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// [`wait_for`], saying what `session` had come to when the wait ran
    /// out ([`Session::state`]).
    fn wait_on(session: &Session, what: &str, mut met: impl FnMut() -> bool) {
        let until = Instant::now() + Duration::from_secs(10);
        while !met() {
            assert!(
                Instant::now() < until,
                "waited ten seconds for {what}: {}",
                session.state()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// A shell started in a pseudo-terminal writes on the session's screen,
    /// reads what is typed to it, starts in the folder it is given, knows
    /// the screen's size, and its end is told.
    #[test]
    fn a_shell_writes_on_its_screen_and_reads_what_is_typed() {
        hear_the_emulator();
        let dir = std::env::temp_dir().canonicalize().unwrap();
        let script = "printf 'at:%s\\n' \"$PWD\"; printf 'size:%s\\n' \"$(stty size)\"; \
                      printf 'term:%s\\n' \"$TERM\"; read line; printf 'got:%s\\n' \"$line\"";
        let size = Size {
            cols: 100,
            rows: 30,
            ..Size::START
        };
        let (session, _told) = Session::start(
            Start {
                program: Some(("/bin/sh".into(), vec!["-c".into(), script.into()])),
                cwd: Some(dir.clone()),
            },
            size,
        )
        .expect("a pseudo-terminal");
        wait_on(&session, "its first lines", || {
            session.text().contains("term:")
        });
        let text = session.text();
        assert!(
            text.contains(&format!("at:{}", dir.display())),
            "in its folder: {text}"
        );
        assert!(text.contains("size:30 100"), "{text}");
        assert!(text.contains("term:xterm-256color"), "{text}");
        assert!(!session.ended(), "{}", session.state());
        session.write(&b"hello\r"[..]);
        wait_on(&session, "what was typed, read", || {
            session.text().contains("got:hello")
        });
        wait_on(&session, "its end", || session.ended());
    }

    /// What a program writes as it ends is on the screen, though the screen
    /// is being read as it comes — a window drawing it. On Linux it was
    /// dropped then ([`SharedScreen`]): this is what the two tests that type
    /// to a shell failed of, now and then, with the shell ended well and
    /// nothing of its last line drawn.
    #[test]
    fn what_a_shell_writes_as_it_ends_is_kept_while_the_screen_is_read() {
        hear_the_emulator();
        for round in 0..30 {
            let script = "read line; printf 'got:%s\\n' \"$line\"";
            let (session, _told) = Session::start(
                Start {
                    program: Some(("/bin/sh".into(), vec!["-c".into(), script.into()])),
                    cwd: None,
                },
                Size::START,
            )
            .expect("a pseudo-terminal");
            // A reader that hardly lets go of the screen.
            let reading = Arc::new(AtomicBool::new(true));
            let reader = {
                let (screen, reading) = (session.screen.clone(), reading.clone());
                std::thread::spawn(move || {
                    while reading.load(Ordering::SeqCst) {
                        let held = screen.lock();
                        std::hint::black_box(held.grid().display_offset());
                        std::thread::sleep(Duration::from_millis(2));
                        drop(held);
                        std::thread::yield_now();
                    }
                })
            };
            session.write(&b"hello\r"[..]);
            wait_on(&session, "its end", || session.ended());
            reading.store(false, Ordering::SeqCst);
            reader.join().unwrap();
            let text = session.text();
            assert!(
                text.contains("got:hello"),
                "round {round}: {}",
                session.state()
            );
        }
    }

    /// What a wait that ran out says ([`Session::state`]) tells a shell
    /// that died of a signal from one that ended, and names the signal;
    /// and what is typed after its thread has gone is said to be so.
    #[test]
    fn a_wait_that_ran_out_says_what_the_shell_came_to() {
        let (session, _told) = Session::start(
            Start {
                program: Some(("/bin/sh".into(), vec!["-c".into(), "kill -HUP $$".into()])),
                cwd: None,
            },
            Size::START,
        )
        .expect("a pseudo-terminal");
        let before = session.state();
        assert!(
            before.contains("typed with no thread to read it: false"),
            "{before}"
        );
        wait_on(&session, "its end", || session.ended());
        let state = session.state();
        assert!(state.contains("end told: true"), "{state}");
        assert!(state.contains("shell ended on: signal: 1"), "{state}");
        wait_on(&session, "its thread, gone", || {
            session.write(&b"late\r"[..]);
            session
                .state()
                .contains("typed with no thread to read it: true")
        });
    }

    /// A shell's end is told with what it ended on, once what it wrote
    /// last is on the screen: what a failed `ssh` said is read there.
    #[test]
    fn a_shells_end_is_told_with_its_status_after_its_last_words() {
        let script = "printf 'last words'; exit 255";
        let (session, mut told) = Session::start(
            Start {
                program: Some(("/bin/sh".into(), vec!["-c".into(), script.into()])),
                cwd: None,
            },
            Size::START,
        )
        .expect("a pseudo-terminal");
        let mut ended = None;
        wait_for("its end, told", || {
            while let Ok(said) = told.try_recv() {
                if let Told::Ended(code) = said {
                    ended = Some((code, session.text()));
                }
            }
            ended.is_some()
        });
        let (code, text) = ended.unwrap();
        assert_eq!(code, Some(255));
        assert!(text.contains("last words"), "{text}");
    }

    /// The user's own shell, started as a terminal starts it — a login
    /// shell, with their profile — is at its prompt in the folder given,
    /// reads what is typed, and ends on `exit`.
    #[test]
    #[ignore = "starts the user's own shell, with their profile"]
    fn the_users_own_shell_starts_in_the_folder() {
        let dir = std::env::temp_dir().canonicalize().unwrap();
        let (session, _told) = Session::start(
            Start {
                program: None,
                cwd: Some(dir.clone()),
            },
            Size::START,
        )
        .expect("a pseudo-terminal");
        session.write(&b"printf 'at:%s\\n' \"$PWD\"\r"[..]);
        let at = format!("at:{}", dir.display());
        wait_for("its folder, printed", || {
            session.text().replace('\n', "").contains(&at)
        });
        assert!(!session.ended());
        session.write(&b"exit\r"[..]);
        wait_for("its end", || session.ended());
    }

    /// A new size reaches the shell: the emulator's grid and the
    /// pseudo-terminal's own.
    #[test]
    fn a_new_size_reaches_the_shell() {
        let script = "read line; stty size";
        let (session, _told) = Session::start(
            Start {
                program: Some(("/bin/sh".into(), vec!["-c".into(), script.into()])),
                cwd: None,
            },
            Size::START,
        )
        .expect("a pseudo-terminal");
        let size = Size {
            cols: 132,
            rows: 43,
            ..Size::START
        };
        session.resize(size);
        assert_eq!(session.size(), size);
        assert_eq!(session.screen.lock().columns(), 132);
        session.write(&b"\r"[..]);
        wait_for("the size, asked after", || {
            session.text().contains("43 132")
        });
    }

    /// A session dropped ends its shell: nothing is left running behind a
    /// closed tab.
    #[test]
    fn a_dropped_session_ends_its_shell() {
        let marker = std::env::temp_dir().join(format!("clew-term-{}", std::process::id()));
        let _ = std::fs::remove_file(&marker);
        // On the hangup a closed terminal sends, the shell writes the file.
        let script = format!(
            "trap 'touch {}; exit' HUP; echo up; while :; do sleep 1; done",
            marker.display()
        );
        let (session, _told) = Session::start(
            Start {
                program: Some(("/bin/sh".into(), vec!["-c".into(), script])),
                cwd: None,
            },
            Size::START,
        )
        .expect("a pseudo-terminal");
        wait_for("the shell", || session.text().contains("up"));
        drop(session);
        wait_for("the hangup", || marker.exists());
        let _ = std::fs::remove_file(&marker);
    }

    /// A screen with no shell is written on by what it is fed, and keeps
    /// what is typed: what the window's tests draw and type against.
    #[test]
    fn a_detached_session_is_fed_and_keeps_what_is_typed() {
        let (session, _told) = Session::detached(Size::START);
        session.feed(b"one\r\n\x1b[31mtwo\x1b[0m");
        assert_eq!(session.text(), "one\ntwo");
        session.write(&b"ls\r"[..]);
        assert_eq!(session.written(), b"ls\r");
        assert!(session.written().is_empty());
    }
}
