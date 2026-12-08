//! The bottom panel's terminals: a shell in a tab, in the open folder — on
//! this machine, or on the folder's host, reached over `ssh`. The
//! session — the shell, its pseudo-terminal, the screen it writes on — is
//! `backend::terminal`'s; the view that draws the screen and takes the keys
//! is `ui::terminal`'s. Here: which are open, which is shown, and what the
//! panel does as they come and go.

use crate::app::prelude::*;
use crate::app::state::PanelKind;
use crate::backend::terminal::{Session, Size as Cells, Start, Told};
use crate::connect::ConnTarget;
use crate::*;

/// One terminal: its tab's id, and its session. Dropped, its shell is told
/// to go.
pub struct Terminal {
    pub tab: u64,
    pub session: Session,
    /// The title its shell gave it, if it gave one.
    pub title: Option<String>,
    /// Its shell is on the open folder's host, reached over `ssh`.
    pub remote: bool,
    /// Its connection failed, or was lost: `ssh` ended on a failure of its
    /// own. Its tab stays until it is closed, with what was on its screen
    /// and what `ssh` said last under it.
    pub lost: bool,
}

impl Terminal {
    /// `bytes` typed, pasted, or reported by the mouse: the shell reads
    /// them, and the screen is back on its last line, nothing selected —
    /// what is typed is typed at the prompt, wherever the screen was
    /// scrolled to.
    fn typed(&self, bytes: Vec<u8>) {
        {
            let mut screen = self.session.screen.lock();
            screen.scroll_display(alacritty_terminal::grid::Scroll::Bottom);
            screen.selection = None;
        }
        self.session.write(bytes);
    }
}

/// The open project's terminals, in the order they were opened.
#[derive(Default)]
pub struct Terminals {
    pub open: Vec<Terminal>,
    /// The tab on screen, while it is open.
    pub shown: Option<u64>,
    /// The last tab id handed out.
    pub last: u64,
    /// The terminal on screen has the keyboard (`TerminalMsg::Keys`).
    pub has_keys: bool,
    /// One is being opened on the folder's host: how it is reached was
    /// asked, and is not known yet (`TerminalMsg::Remote`).
    pub reaching: bool,
}

impl std::fmt::Debug for Terminals {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Terminals")
            .field("open", &self.open.iter().map(|t| t.tab).collect::<Vec<_>>())
            .field("shown", &self.shown)
            .field("has_keys", &self.has_keys)
            .finish()
    }
}

impl Terminals {
    pub fn get(&self, tab: u64) -> Option<&Terminal> {
        self.open.iter().find(|t| t.tab == tab)
    }

    /// The terminal on screen: the one shown last while it is open, else
    /// the newest.
    pub fn shown(&self) -> Option<&Terminal> {
        self.shown
            .and_then(|tab| self.get(tab))
            .or_else(|| self.open.last())
    }

    /// Each tab's name: "Terminal", numbered from the second on.
    pub fn labels(&self) -> Vec<String> {
        (0..self.open.len())
            .map(|i| match i {
                0 => tr!("Terminal").to_string(),
                n => format!("{} ({})", tr!("Terminal"), n + 1),
            })
            .collect()
    }
}

impl App {
    /// Why a terminal cannot open now, or `None` where one can: its shell
    /// starts in the open folder, where that is.
    pub(crate) fn terminal_why_not(&self) -> Option<&'static str> {
        self.proj
            .project
            .is_none()
            .then_some(tr!("Open a folder first"))
    }

    /// Which of its kinds the bottom panel draws: its terminals only while
    /// one is open, a walkthrough's step only while a tour is — and
    /// neither under the tour of Clew, which shows the runs.
    pub(crate) fn panel_kind_shown(&self) -> PanelKind {
        match self.panel_kind {
            PanelKind::Terminals
                if !self.proj.terminals.open.is_empty() && self.tutorial.is_none() =>
            {
                PanelKind::Terminals
            }
            PanelKind::Walk if self.walk_panel_able() => PanelKind::Walk,
            _ => PanelKind::Runs,
        }
    }

    /// Whether a terminal is drawn now.
    pub(crate) fn terminal_on_screen(&self) -> bool {
        self.show_bottom && self.panel_kind_shown() == PanelKind::Terminals
    }

    /// Whether the terminal on screen has the keyboard: its Escape, and
    /// off macOS its Ctrl chords, are its shell's and not the window's.
    pub(crate) fn terminal_has_keys(&self) -> bool {
        self.proj.terminals.has_keys && self.terminal_on_screen()
    }

    /// The keys are no terminal's once none is drawn: its view went with
    /// the panel, and told nothing as it went.
    pub(crate) fn settle_terminal_keys(&mut self) {
        if self.proj.terminals.has_keys && !self.terminal_on_screen() {
            self.proj.terminals.has_keys = false;
        }
    }

    /// Show the panel on its runs: one started, or came to something to
    /// see.
    pub(crate) fn show_runs_panel(&mut self) {
        self.show_bottom = true;
        self.panel_kind = PanelKind::Runs;
    }

    /// Whether the runs are not to be seen: the panel is hidden, or shows
    /// its terminals.
    pub(crate) fn runs_hidden(&self) -> bool {
        !self.show_bottom || self.panel_kind_shown() != PanelKind::Runs
    }

    /// Show the bottom panel on `kind`. The terminals have no empty state:
    /// where none is open, one is opened — and where none can be, the runs
    /// are shown, as they are for a walkthrough's step with no tour open.
    pub(crate) fn show_panel(&mut self, kind: PanelKind) -> Task<Message> {
        match kind {
            PanelKind::Terminals if self.tutorial.is_none() => {
                match self.proj.terminals.shown().map(|t| t.tab) {
                    Some(tab) => self.show_terminal(tab),
                    None if self.terminal_why_not().is_none() => self.open_terminal(),
                    None => {
                        self.show_runs_panel();
                        Task::none()
                    }
                }
            }
            // The step being walked: with no tour open there is none.
            PanelKind::Walk if self.walk_panel_able() => {
                self.show_bottom = true;
                self.panel_kind = PanelKind::Walk;
                Task::none()
            }
            _ => {
                self.show_runs_panel();
                Task::none()
            }
        }
    }

    pub(crate) fn update_terminal(&mut self, message: TerminalMsg) -> Task<Message> {
        match message {
            TerminalMsg::New => self.open_terminal(),
            TerminalMsg::Show(tab) => self.show_terminal(tab),
            TerminalMsg::Close(tab) => self.close_terminal(tab),
            TerminalMsg::Told { tab, told, .. } => self.on_terminal_told(tab, told),
            TerminalMsg::Typed { tab, bytes } => {
                // One whose connection is lost has no shell to read it.
                if let Some(terminal) = self.proj.terminals.get(tab)
                    && !terminal.lost
                {
                    terminal.typed(bytes);
                }
                Task::none()
            }
            TerminalMsg::Sized { tab, size } => {
                if let Some(terminal) = self.proj.terminals.get(tab) {
                    terminal.session.resize(size);
                }
                Task::none()
            }
            TerminalMsg::Keys(has) => {
                self.proj.terminals.has_keys = has;
                if has {
                    // The keys are the terminal's now, not the code's.
                    self.code_focused = false;
                }
                Task::none()
            }
            TerminalMsg::Remote { program, args, .. } => {
                self.proj.terminals.reaching = false;
                self.start_terminal(
                    Start {
                        program: Some((program, args)),
                        cwd: None,
                    },
                    true,
                )
            }
        }
    }

    /// Open a terminal in a tab of its own: the user's shell, started in
    /// the open folder, shown and given the keyboard.
    pub(crate) fn open_terminal(&mut self) -> Task<Message> {
        if let Some(why) = self.terminal_why_not() {
            self.status = why.into();
            return Task::none();
        }
        let Some(root) = self.proj.project.as_ref().map(|p| p.root.clone()) else {
            return Task::none();
        };
        match &self.connection {
            ConnTarget::Local => self.start_terminal(
                Start {
                    program: None,
                    cwd: Some(root),
                },
                false,
            ),
            // On the folder's host: `ssh` there, run as the connection's
            // own calls are — which is asked first, and one at a time: a
            // second press before the answer opens no second terminal.
            ConnTarget::Ssh { .. } if self.proj.terminals.reaching => Task::none(),
            ConnTarget::Ssh { label, args } => {
                let reach = crate::server::terminal_shell(
                    label.clone(),
                    args.clone(),
                    root.to_string_lossy().into_owned(),
                );
                self.proj.terminals.reaching = true;
                let stamp = self.stamp();
                Task::perform(reach, move |(program, args)| {
                    Message::Terminal(TerminalMsg::Remote {
                        stamp: stamp.clone(),
                        program,
                        args,
                    })
                })
            }
        }
    }

    /// Start `start`'s shell in a tab of its own, shown and given the
    /// keyboard. `remote`: it is on the folder's host.
    fn start_terminal(&mut self, start: Start, remote: bool) -> Task<Message> {
        let size = self.terminal_cells();
        let (session, told) = match start_session(start, size) {
            Ok(started) => started,
            Err(why) => {
                self.status = tr!("The terminal did not start: {why}", why = why.to_string());
                return Task::none();
            }
        };
        let terminals = &mut self.proj.terminals;
        terminals.last += 1;
        let tab = terminals.last;
        terminals.open.push(Terminal {
            tab,
            session,
            title: None,
            remote,
            lost: false,
        });
        let stamp = self.stamp();
        Task::batch([
            Task::run(told, move |told| {
                Message::Terminal(TerminalMsg::Told {
                    stamp: stamp.clone(),
                    tab,
                    told,
                })
            }),
            self.show_terminal(tab),
        ])
    }

    /// Show terminal `tab`, and give it the keyboard.
    pub(crate) fn show_terminal(&mut self, tab: u64) -> Task<Message> {
        if self.proj.terminals.get(tab).is_none() {
            return Task::none();
        }
        self.proj.terminals.shown = Some(tab);
        self.panel_kind = PanelKind::Terminals;
        self.show_bottom = true;
        if !self.terminal_on_screen() {
            return Task::none();
        }
        // Told by its view too, once it has them (`TerminalMsg::Keys`):
        // said here so that the first key is its shell's.
        self.proj.terminals.has_keys = true;
        self.code_focused = false;
        operation::focus(crate::ui::terminal::view_id())
    }

    /// Close terminal `tab`: its shell is told to go, and the tab next to
    /// it is shown in its place. The last one closed, the panel shows its
    /// runs while there are any, and goes where there are none.
    pub(crate) fn close_terminal(&mut self, tab: u64) -> Task<Message> {
        let was_on_screen = self.terminal_on_screen();
        let had_keys = self.terminal_has_keys();
        let terminals = &mut self.proj.terminals;
        let Some(at) = terminals.open.iter().position(|t| t.tab == tab) else {
            return Task::none();
        };
        let was_shown = terminals.shown().map(|t| t.tab) == Some(tab);
        drop(terminals.open.remove(at));
        if !was_shown {
            return Task::none();
        }
        // The tab after it, else the one before.
        let next = terminals
            .open
            .get(at)
            .or_else(|| at.checked_sub(1).and_then(|i| terminals.open.get(i)))
            .map(|t| t.tab);
        terminals.shown = next;
        match next {
            Some(next) if was_on_screen && had_keys => self.show_terminal(next),
            Some(_) => Task::none(),
            None => {
                terminals.has_keys = false;
                if was_on_screen {
                    // What else the panel holds is shown; with nothing
                    // else in it, it goes, and the code has its room back.
                    self.show_bottom = !self.run_tabs().is_empty() || self.proj.proof.is_some();
                    if self.show_bottom {
                        self.panel_kind = PanelKind::Runs;
                    }
                }
                if had_keys {
                    // The keys go back where they are read from.
                    self.code_focused = true;
                }
                Task::none()
            }
        }
    }

    fn on_terminal_told(&mut self, tab: u64, told: Told) -> Task<Message> {
        match told {
            // Drawn as it is now, by the view this update is followed by.
            Told::Changed => {
                if let Some(terminal) = self.proj.terminals.get(tab) {
                    terminal.session.seen();
                }
                Task::none()
            }
            Told::Title(title) => {
                if let Some(terminal) = self.proj.terminals.open.iter_mut().find(|t| t.tab == tab) {
                    terminal.title = title.filter(|t| !t.trim().is_empty());
                }
                Task::none()
            }
            // What colour the window draws `index` in: a program asks to
            // tell a dark ground from a light one.
            Told::ColourAsked { index, answer } => {
                if let Some(terminal) = self.proj.terminals.get(tab) {
                    let colour = crate::ui::terminal::indexed_rgb(index);
                    terminal.session.write(answer(colour).into_bytes());
                }
                Task::none()
            }
            // Its shell gone (`exit`, ^D), a terminal has nothing left to
            // do: its tab goes with it. Not where it was `ssh` that failed
            // — a host not reached, a connection dropped: that tab stays,
            // with what was on its screen and what `ssh` said of it, which
            // would be gone before it was read.
            Told::Ended(code) => {
                let open = &mut self.proj.terminals.open;
                if let Some(terminal) = open.iter_mut().find(|t| t.tab == tab)
                    && terminal.remote
                    && code == Some(SSH_FAILED)
                {
                    terminal.lost = true;
                    return Task::none();
                }
                self.close_terminal(tab)
            }
        }
    }

    /// The cells a new terminal's view will hold, near enough: the view
    /// says exactly once it is laid out (`TerminalMsg::Sized`), and a
    /// shell started at the right width draws its first prompt once.
    fn terminal_cells(&self) -> Cells {
        // The panel lies under the code and its margin: the window less
        // the sidebar, the tool strip and the sheet's own edge; its head
        // and the rule under it over the screen.
        let mut width = self.window_width - crate::ui::STRIP_W - 8.0;
        if self.show_left_sidebar {
            width -= self.sidebar_width;
        }
        crate::ui::terminal::cells(
            iced::Size::new(width, self.bottom_shown_height() - 33.0),
            self.font_size,
        )
    }
}

/// What `ssh` exits on for a failure of its own — the connection, the host
/// key, the login. Any other status is the remote shell's.
const SSH_FAILED: i32 = 255;

/// Start `start`'s shell.
#[cfg(not(test))]
fn start_session(
    start: Start,
    size: Cells,
) -> std::io::Result<(
    Session,
    iced::futures::channel::mpsc::UnboundedReceiver<Told>,
)> {
    Session::start(start, size)
}

/// Under test no shell is started: a screen, fed by the test.
#[cfg(test)]
fn start_session(
    _start: Start,
    size: Cells,
) -> std::io::Result<(
    Session,
    iced::futures::channel::mpsc::UnboundedReceiver<Told>,
)> {
    Ok(Session::detached(size))
}
