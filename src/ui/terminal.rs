//! A terminal's view: its screen drawn cell by cell in the code's face, and
//! the keys, the mouse and the clipboard turned into what its shell reads.
//! The screen is the emulator's (`backend::terminal`); which terminal is
//! shown, and what the panel does round it, is `app::terminal`'s.

use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point as GridPoint, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::TermMode;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::color::Colors;
use alacritty_terminal::vte::ansi::{Color as Ansi, CursorShape, NamedColor, Rgb};
use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::operation::Focusable;
use iced::advanced::widget::{Id, Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, input_method, mouse, renderer};
use iced::advanced::{InputMethod, text::Renderer as _};
use iced::keyboard::{self, Key, Modifiers, key::Named};
use iced::{Color, Element, Event, Length, Pixels, Point, Rectangle, Size};

use super::ts;
use crate::backend::terminal::{Session, Size as Cells};
use crate::{App, Message, TerminalMsg, fonts, theme};

/// The view's id: what gives it the keyboard (`App::show_terminal`).
pub(crate) fn view_id() -> iced::widget::Id {
    iced::widget::Id::new("clew-terminal")
}

/// Room round the screen, inside the panel.
const PAD_X: f32 = 10.0;
const PAD_Y: f32 = 6.0;

/// One cell at `font_size`: the code face's advance wide, its own line
/// tall — the height its box-drawing characters are cut to meet at.
fn cell(font_size: f32) -> Size {
    Size::new(
        super::panes::mono_advance(font_size),
        ts::MONO.normal(font_size),
    )
}

/// The cells a view `room` large holds at `font_size`.
pub(crate) fn cells(room: Size, font_size: f32) -> Cells {
    let cell = cell(font_size);
    let fit = |room: f32, pad: f32, cell: f32, least: f32, most: f32| {
        ((room - 2.0 * pad) / cell).floor().clamp(least, most) as u16
    };
    Cells {
        cols: fit(room.width, PAD_X, cell.width, 2.0, 1000.0),
        rows: fit(room.height, PAD_Y, cell.height, 1.0, 500.0),
        cell_w: cell.width.round() as u16,
        cell_h: cell.height.round() as u16,
    }
}

/// The terminal on screen, for the panel's body.
pub(crate) fn view(app: &App) -> Element<'_, Message> {
    let Some(terminal) = app.proj.terminals.shown() else {
        return iced::widget::space().into();
    };
    // Something over the panel holding the keys takes them from it, and so
    // does the code once it is read again.
    let held_above =
        super::active_overlay(app).is_some_and(|o| o.holds_keys()) || app.tutorial.is_some();
    let view = Element::new(TerminalView {
        session: &terminal.session,
        tab: terminal.tab,
        font_size: app.font_size,
        release: app.code_focused || held_above,
        ended: terminal.lost,
    });
    // It has a code of jump mode's, which gives it the keys as its tab
    // does.
    super::jump::panel(view, Message::Terminal(TerminalMsg::Show(terminal.tab)))
}

// ---------------------------------------------------------------- colours

fn rgb(c: Rgb) -> Color {
    Color::from_rgb8(c.r, c.g, c.b)
}

/// The ground a terminal is drawn on: the panel's.
fn ground() -> Color {
    theme::bg()
}

/// The colour the window draws the emulator's `index` in: the sixteen the
/// theme has for each appearance, xterm's cube and greys, then the named
/// ones — the text's, the ground's, the cursor's, the dimmed sixteen.
pub(crate) fn indexed(index: usize) -> Color {
    const BACKGROUND: usize = NamedColor::Background as usize;
    const DIM_BLACK: usize = NamedColor::DimBlack as usize;
    const DIM_WHITE: usize = NamedColor::DimWhite as usize;
    const BRIGHT_FOREGROUND: usize = NamedColor::BrightForeground as usize;
    const DIM_FOREGROUND: usize = NamedColor::DimForeground as usize;
    match index {
        0..=15 => theme::ansi(index as u8),
        16..=231 => {
            let i = index - 16;
            let level = |n: usize| if n == 0 { 0 } else { 55 + 40 * n as u8 };
            Color::from_rgb8(level(i / 36), level((i / 6) % 6), level(i % 6))
        }
        232..=255 => {
            let v = 8 + 10 * (index - 232) as u8;
            Color::from_rgb8(v, v, v)
        }
        BACKGROUND => ground(),
        DIM_BLACK..=DIM_WHITE => dimmed(theme::ansi((index - DIM_BLACK) as u8)),
        BRIGHT_FOREGROUND => theme::fg_bright(),
        DIM_FOREGROUND => theme::fg_muted(),
        // The text's, the cursor's, and anything past the table.
        _ => theme::fg(),
    }
}

/// [`indexed`], as a program that asks is told it.
pub(crate) fn indexed_rgb(index: usize) -> Rgb {
    let c = indexed(index).into_rgba8();
    Rgb {
        r: c[0],
        g: c[1],
        b: c[2],
    }
}

/// Faint text (SGR 2): two thirds there.
fn dimmed(color: Color) -> Color {
    Color {
        a: color.a * 0.66,
        ..color
    }
}

/// Black and white as they are: black, a dark grey, a light grey, white.
/// The theme's sixteen bend the four to be read as words on the sheet — a
/// light sheet's "white" is a grey and its "bright white" near black, a
/// dark one's "black" a grey — which is wrong of a ground a program
/// paints, and of what it writes on one: a white bar came out dark, and
/// "white on red" dark on red.
fn literal(index: usize) -> Option<Color> {
    Some(match index {
        0 => LITERAL_BLACK,
        8 => Color::from_rgb8(0x57, 0x60, 0x6a),
        7 => Color::from_rgb8(0xd0, 0xd7, 0xde),
        15 => LITERAL_WHITE,
        _ => return None,
    })
}

const LITERAL_BLACK: Color = Color::from_rgb(
    0x1f as f32 / 255.0,
    0x23 as f32 / 255.0,
    0x28 as f32 / 255.0,
);
const LITERAL_WHITE: Color = Color::WHITE;

/// A cell's colour: the one a program set for its index (OSC 4, 10, 11)
/// where it set one, else the window's — with black and white as they are
/// (`as_painted`) for a ground, and for words on a painted ground.
fn colour(c: Ansi, set: &Colors, as_painted: bool) -> Color {
    let of = |index: usize| {
        set[index]
            .map(rgb)
            .or_else(|| literal(index).filter(|_| as_painted))
            .unwrap_or_else(|| indexed(index))
    };
    match c {
        Ansi::Spec(c) => rgb(c),
        Ansi::Named(named) => of(named as usize),
        Ansi::Indexed(index) => of(index as usize),
    }
}

/// A colour's relative luminance (WCAG's).
fn luminance(c: Color) -> f32 {
    let linear = |v: f32| {
        if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
}

fn contrast(a: Color, b: Color) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The least contrast words keep with a ground a program painted.
const LEAST_CONTRAST: f32 = 3.0;

/// `words` as they can be read on the painted `ground`: themselves where
/// they stand out from it, else black or white, whichever does more. The
/// sixteen are deep on a light sheet and pale on a dark one, to be read as
/// words on it; a program that paints a ground with one and writes on it
/// with another counted on neither.
pub(crate) fn legible(words: Color, ground: Color) -> Color {
    if contrast(words, ground) >= LEAST_CONTRAST {
        words
    } else if contrast(LITERAL_BLACK, ground) >= contrast(LITERAL_WHITE, ground) {
        LITERAL_BLACK
    } else {
        LITERAL_WHITE
    }
}

/// Whether a cell's ground is the terminal's own, which is not painted.
fn plain_ground(c: Ansi, set: &Colors) -> bool {
    matches!(c, Ansi::Named(NamedColor::Background))
        && set[NamedColor::Background as usize].is_none()
}

// ------------------------------------------------------------------- keys

/// What a key pressed in a terminal does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum KeyDoes {
    /// These bytes go to the shell.
    Send(Vec<u8>),
    /// All there is to scroll through is selected.
    SelectAll,
    /// What is selected goes to the clipboard.
    Copy,
    /// The clipboard is typed.
    Paste,
    /// The screen scrolls through what ran off it.
    Scroll(ScrollTo),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScrollTo {
    PageUp,
    PageDown,
    Top,
    Bottom,
}

/// What `key` does in a terminal whose programs set `mode`, or `None` for a
/// key that is not the terminal's (the window's shortcuts). `text` is what
/// the press types. `mac`: the keys are a Mac's — ⌘ copies and pastes, and
/// Option composes a character; elsewhere Ctrl+Shift does, and Alt is Meta.
///
/// The bytes are xterm's: what readline, vim and the rest are written to
/// read.
pub(crate) fn key_does(
    key: &Key,
    modifiers: Modifiers,
    text: Option<&str>,
    mode: TermMode,
    mac: bool,
) -> Option<KeyDoes> {
    let send = |bytes: &[u8]| Some(KeyDoes::Send(bytes.to_vec()));
    let (ctrl, alt, shift) = (modifiers.control(), modifiers.alt(), modifiers.shift());
    let letter = |c: &str| c.chars().next().map(|c| c.to_ascii_lowercase());
    if modifiers.logo() {
        if !mac {
            // The system's own key, elsewhere.
            return None;
        }
        // ⌘ is the window's — its shortcuts — but for what a Mac's
        // terminal does with it: select all, copy, paste, and the line's
        // two ends.
        return match key.as_ref() {
            Key::Character(c) if !ctrl && !alt && !shift => match letter(c) {
                Some('a') => Some(KeyDoes::SelectAll),
                Some('c') => Some(KeyDoes::Copy),
                Some('v') => Some(KeyDoes::Paste),
                _ => None,
            },
            Key::Named(Named::ArrowLeft) => send(b"\x01"),
            Key::Named(Named::ArrowRight) => send(b"\x05"),
            Key::Named(Named::Backspace) => send(b"\x15"),
            _ => None,
        };
    }
    if !mac && ctrl && shift {
        // Off a Mac, Ctrl with Shift is the window's — its shortcuts are
        // spelled so there — but for the terminal's own copy and paste.
        if let Key::Character(c) = key.as_ref() {
            return match letter(c) {
                Some('c') => Some(KeyDoes::Copy),
                Some('v') => Some(KeyDoes::Paste),
                _ => None,
            };
        }
    }
    // xterm's modifier parameter: 1, plus 1 for Shift, 2 for Alt, 4 for Ctrl.
    let held = 1 + u8::from(shift) + 2 * u8::from(alt) + 4 * u8::from(ctrl);
    let app_cursor = mode.contains(TermMode::APP_CURSOR);
    // An arrow, Home or End: `ESC [ A`, `ESC O A` where a program asked for
    // application cursor keys, `ESC [ 1 ; m A` with a modifier held.
    let lettered = |c: char| {
        Some(KeyDoes::Send(
            match (held, app_cursor) {
                (1, false) => format!("\x1b[{c}"),
                (1, true) => format!("\x1bO{c}"),
                _ => format!("\x1b[1;{held}{c}"),
            }
            .into_bytes(),
        ))
    };
    // The numbered keys: `ESC [ n ~`.
    let numbered = |n: u8| {
        Some(KeyDoes::Send(
            match held {
                1 => format!("\x1b[{n}~"),
                _ => format!("\x1b[{n};{held}~"),
            }
            .into_bytes(),
        ))
    };
    // F1 to F4: `ESC O P` to `ESC O S`.
    let function = |c: char| {
        Some(KeyDoes::Send(
            match held {
                1 => format!("\x1bO{c}"),
                _ => format!("\x1b[1;{held}{c}"),
            }
            .into_bytes(),
        ))
    };
    let scrolled = !mode.contains(TermMode::ALT_SCREEN) && shift && !ctrl && !alt;
    // On a Mac, Option with an arrow walks the line a word at a time, and
    // with ⌫ takes the word before the cursor: Meta-b, Meta-f, Meta-⌫.
    let word = mac && alt && !ctrl && !shift;
    if let Key::Named(named) = key.as_ref() {
        match named {
            Named::Enter => return if alt { send(b"\x1b\r") } else { send(b"\r") },
            Named::Backspace => {
                return match (alt, ctrl) {
                    (true, _) => send(b"\x1b\x7f"),
                    (false, true) => send(b"\x08"),
                    (false, false) => send(b"\x7f"),
                };
            }
            Named::Tab => return if shift { send(b"\x1b[Z") } else { send(b"\t") },
            Named::Escape => return send(b"\x1b"),
            Named::Space if ctrl => return send(b"\0"),
            Named::ArrowLeft if word => return send(b"\x1bb"),
            Named::ArrowRight if word => return send(b"\x1bf"),
            Named::Delete if word => return send(b"\x1bd"),
            Named::ArrowUp => return lettered('A'),
            Named::ArrowDown => return lettered('B'),
            Named::ArrowRight => return lettered('C'),
            Named::ArrowLeft => return lettered('D'),
            Named::PageUp if scrolled => return Some(KeyDoes::Scroll(ScrollTo::PageUp)),
            Named::PageDown if scrolled => return Some(KeyDoes::Scroll(ScrollTo::PageDown)),
            Named::Home if scrolled => return Some(KeyDoes::Scroll(ScrollTo::Top)),
            Named::End if scrolled => return Some(KeyDoes::Scroll(ScrollTo::Bottom)),
            Named::Home => return lettered('H'),
            Named::End => return lettered('F'),
            Named::Insert if shift && !mac => return Some(KeyDoes::Paste),
            Named::Insert => return numbered(2),
            Named::Delete => return numbered(3),
            Named::PageUp => return numbered(5),
            Named::PageDown => return numbered(6),
            Named::F1 => return function('P'),
            Named::F2 => return function('Q'),
            Named::F3 => return function('R'),
            Named::F4 => return function('S'),
            Named::F5 => return numbered(15),
            Named::F6 => return numbered(17),
            Named::F7 => return numbered(18),
            Named::F8 => return numbered(19),
            Named::F9 => return numbered(20),
            Named::F10 => return numbered(21),
            Named::F11 => return numbered(23),
            Named::F12 => return numbered(24),
            _ => {}
        }
    }
    if let Key::Character(c) = key.as_ref() {
        if ctrl {
            // Ctrl with a key is that key's control code: ^C is 3.
            let code = match letter(c)? {
                c @ 'a'..='z' => c as u8 - b'a' + 1,
                '@' | '2' | ' ' => 0x00,
                '[' | '3' => 0x1b,
                '\\' | '4' => 0x1c,
                ']' | '5' => 0x1d,
                '^' | '6' => 0x1e,
                '_' | '-' | '7' | '/' => 0x1f,
                '?' | '8' => 0x7f,
                _ => return None,
            };
            return Some(KeyDoes::Send(if alt {
                vec![0x1b, code]
            } else {
                vec![code]
            }));
        }
        if alt && !mac {
            // Alt is Meta: the key, after an Escape.
            let mut bytes = vec![0x1b];
            bytes.extend_from_slice(text.filter(|t| !t.is_empty()).unwrap_or(c).as_bytes());
            return Some(KeyDoes::Send(bytes));
        }
    }
    // What the press types.
    let typed = text.filter(|t| !t.is_empty() && !t.chars().any(char::is_control))?;
    send(typed.as_bytes())
}

/// Whether a key that reaches the window's own handler while a terminal
/// has the keyboard is the terminal's all the same: its Escape, and off a
/// Mac its Ctrl chords.
pub(crate) fn keeps(key: &Key, modifiers: Modifiers) -> bool {
    let mac = cfg!(target_os = "macos");
    key_does(key, modifiers, None, TermMode::empty(), mac).is_some()
}

/// What pasting `text` types: as it is between the marks a program asked
/// for (bracketed paste — it is then text, not commands, even with line
/// ends in it), with nothing in it that could close them; else with each
/// line end the Return a key would type.
pub(crate) fn paste_bytes(text: &str, bracketed: bool) -> Vec<u8> {
    if bracketed {
        let clean: String = text
            .chars()
            .filter(|c| *c != '\x1b' && *c != '\x03')
            .collect();
        format!("\x1b[200~{clean}\x1b[201~").into_bytes()
    } else {
        text.replace("\r\n", "\r").replace('\n', "\r").into_bytes()
    }
}

/// What a program that asked for the mouse is told of it: button `code`
/// (0 to 2; 64 and 65 the wheel; 32 more for a move) pressed or let go at
/// cell `col`, `row`, in the form it asked for.
pub(crate) fn mouse_report(
    code: u8,
    pressed: bool,
    (col, row): (usize, usize),
    modifiers: Modifiers,
    mode: TermMode,
) -> Option<Vec<u8>> {
    let held = 4 * u8::from(modifiers.shift())
        + 8 * u8::from(modifiers.alt())
        + 16 * u8::from(modifiers.control());
    if mode.contains(TermMode::SGR_MOUSE) {
        let end = if pressed { 'M' } else { 'm' };
        return Some(format!("\x1b[<{};{};{}{end}", code + held, col + 1, row + 1).into_bytes());
    }
    // The older form holds a cell in a byte: none past the 223rd.
    if col >= 223 || row >= 223 {
        return None;
    }
    let code = if pressed { code } else { 3 } + held;
    Some(vec![
        0x1b,
        b'[',
        b'M',
        32 + code,
        33 + col as u8,
        33 + row as u8,
    ])
}

// ----------------------------------------------------------------- widget

struct TerminalView<'a> {
    session: &'a Session,
    tab: u64,
    font_size: f32,
    /// Something else holds the keys: the terminal lets them go.
    release: bool,
    /// Its shell is gone and its screen is kept to be read: no cursor.
    ended: bool,
}

#[derive(Default)]
struct State {
    focused: bool,
    /// Whether the window was last told it has the keyboard.
    told: bool,
    /// The size last asked for, and of which terminal: asked once.
    asked: Option<(u64, Cells)>,
    /// A selection is being dragged out.
    selecting: bool,
    /// The button a program was told is down.
    held: Option<u8>,
    /// The cell a program was last told the pointer is on.
    reported: Option<(usize, usize)>,
    /// What is left of the wheel's turns, in lines.
    wheel: f32,
    last_click: Option<mouse::Click>,
    modifiers: Modifiers,
    /// What an input method is composing, shown over the cursor.
    preedit: Option<input_method::Preedit>,
}

impl Focusable for State {
    fn is_focused(&self) -> bool {
        self.focused
    }

    fn focus(&mut self) {
        self.focused = true;
    }

    fn unfocus(&mut self) {
        self.focused = false;
    }
}

/// A run of cells in one row painted alike.
struct Ground {
    row: usize,
    from: usize,
    to: usize,
    color: Color,
}

/// A run of characters in one row set alike.
struct Words {
    row: usize,
    col: usize,
    cells: usize,
    text: String,
    color: Color,
    bold: bool,
    italic: bool,
    /// Characters the code face may not have, or that take two cells: set
    /// one to a run, shaped in full.
    alone: bool,
}

/// A line under or through a run of cells.
struct Rule {
    row: usize,
    from: usize,
    to: usize,
    through: bool,
    color: Color,
}

/// Whether `c` is set in a run with its neighbours: a character the code
/// face has, one cell wide — ASCII, and the box-drawing and block
/// characters a program draws its frames with.
fn in_face(c: char) -> bool {
    c.is_ascii_graphic() || ('\u{2500}'..='\u{259f}').contains(&c)
}

impl TerminalView<'_> {
    /// The cell under `position`, as the emulator counts them (a line that
    /// ran off the top is below zero), with the half of it pointed at, and
    /// as the screen counts them.
    fn cell_at(&self, bounds: Rectangle, position: Point) -> (GridPoint, Side, (usize, usize)) {
        let cell = cell(self.font_size);
        let screen = self.session.screen.lock();
        let x = ((position.x - bounds.x - PAD_X) / cell.width).max(0.0);
        let y = ((position.y - bounds.y - PAD_Y) / cell.height).max(0.0);
        let col = (x as usize).min(screen.columns().saturating_sub(1));
        let row = (y as usize).min(screen.screen_lines().saturating_sub(1));
        let side = if x.fract() < 0.5 {
            Side::Left
        } else {
            Side::Right
        };
        let line = Line(row as i32 - screen.grid().display_offset() as i32);
        (GridPoint::new(line, Column(col)), side, (col, row))
    }

    fn mode(&self) -> TermMode {
        *self.session.screen.lock().mode()
    }

    fn typed(&self, shell: &mut Shell<'_, Message>, bytes: Vec<u8>) {
        shell.publish(Message::Terminal(TerminalMsg::Typed {
            tab: self.tab,
            bytes,
        }));
        shell.capture_event();
        shell.request_redraw();
    }

    /// Where the cursor's cell is drawn, for an input method to open at.
    fn cursor_rect(&self, bounds: Rectangle) -> Rectangle {
        let cell = cell(self.font_size);
        let screen = self.session.screen.lock();
        let at = screen.grid().cursor.point;
        let row = (at.line.0 + screen.grid().display_offset() as i32).max(0) as f32;
        Rectangle::new(
            Point::new(
                bounds.x + PAD_X + at.column.0 as f32 * cell.width,
                bounds.y + PAD_Y + row * cell.height,
            ),
            cell,
        )
    }
}

impl Widget<Message, iced::Theme, iced::Renderer> for TerminalView<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        _renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let id: Id = view_id();
        operation.focusable(Some(&id), layout.bounds(), state);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let bounds = layout.bounds();
        if self.release {
            state.focused = false;
        }
        // The cells the view holds, said once each time they change: the
        // emulator's grid and the shell's own idea of its size follow.
        let fits = cells(bounds.size(), self.font_size);
        if fits != self.session.size() && state.asked != Some((self.tab, fits)) {
            state.asked = Some((self.tab, fits));
            shell.publish(Message::Terminal(TerminalMsg::Sized {
                tab: self.tab,
                size: fits,
            }));
        }
        let cell = cell(self.font_size);
        match event {
            Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
                state.modifiers = *modifiers;
            }
            Event::Mouse(mouse::Event::ButtonPressed(button)) => {
                // A press on the terminal gives it the keyboard; one
                // anywhere else takes it away, as a text field's does.
                let over = cursor.position_over(bounds);
                state.focused = over.is_some();
                let Some(at) = over else {
                    return self.tell(state, shell);
                };
                let (point, side, on) = self.cell_at(bounds, at);
                let mode = self.mode();
                // A program that asked for the mouse has it, but with
                // Shift held, which keeps it for selecting.
                if mode.intersects(TermMode::MOUSE_MODE) && !state.modifiers.shift() {
                    let code = match button {
                        mouse::Button::Left => 0,
                        mouse::Button::Middle => 1,
                        mouse::Button::Right => 2,
                        _ => return self.tell(state, shell),
                    };
                    state.held = Some(code);
                    state.reported = Some(on);
                    if let Some(report) = mouse_report(code, true, on, state.modifiers, mode) {
                        self.session.write(report);
                    }
                } else if *button == mouse::Button::Left {
                    // A press starts a selection: by the character, by the
                    // word on a second press, by the line on a third.
                    let click = mouse::Click::new(at, mouse::Button::Left, state.last_click);
                    let by = match click.kind() {
                        mouse::click::Kind::Single => SelectionType::Simple,
                        mouse::click::Kind::Double => SelectionType::Semantic,
                        mouse::click::Kind::Triple => SelectionType::Lines,
                    };
                    state.last_click = Some(click);
                    state.selecting = true;
                    self.session.screen.lock().selection = Some(Selection::new(by, point, side));
                }
                shell.capture_event();
                shell.request_redraw();
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                if state.selecting {
                    let (point, side, _) = self.cell_at(bounds, *position);
                    if let Some(selection) = self.session.screen.lock().selection.as_mut() {
                        selection.update(point, side);
                    }
                    shell.request_redraw();
                } else if bounds.contains(*position) || state.held.is_some() {
                    let mode = self.mode();
                    let moves = mode.contains(TermMode::MOUSE_MOTION)
                        || (mode.contains(TermMode::MOUSE_DRAG) && state.held.is_some());
                    let (_, _, on) = self.cell_at(bounds, *position);
                    if moves && !state.modifiers.shift() && state.reported != Some(on) {
                        state.reported = Some(on);
                        // 3: no button, in a move.
                        let code = 32 + state.held.unwrap_or(3);
                        if let Some(report) = mouse_report(code, true, on, state.modifiers, mode) {
                            self.session.write(report);
                        }
                    }
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(button)) => {
                if state.selecting && *button == mouse::Button::Left {
                    state.selecting = false;
                    // A press that dragged nothing out selects nothing.
                    let mut screen = self.session.screen.lock();
                    if screen.selection.as_ref().is_some_and(Selection::is_empty) {
                        screen.selection = None;
                    }
                    shell.request_redraw();
                }
                if let Some(code) = state.held.take() {
                    let on = match cursor.position() {
                        Some(at) => self.cell_at(bounds, at).2,
                        None => state.reported.unwrap_or_default(),
                    };
                    let mode = self.mode();
                    if let Some(report) = mouse_report(code, false, on, state.modifiers, mode) {
                        self.session.write(report);
                    }
                }
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let Some(at) = cursor.position_over(bounds) else {
                    return self.tell(state, shell);
                };
                state.wheel += match delta {
                    mouse::ScrollDelta::Lines { y, .. } => *y * 3.0,
                    mouse::ScrollDelta::Pixels { y, .. } => *y / cell.height,
                };
                let lines = state.wheel.trunc();
                state.wheel -= lines;
                let (up, count) = (lines > 0.0, lines.abs() as usize);
                shell.capture_event();
                if count == 0 {
                    return self.tell(state, shell);
                }
                let mode = self.mode();
                if mode.intersects(TermMode::MOUSE_MODE) && !state.modifiers.shift() {
                    // The wheel is the program's: its buttons 64 and 65.
                    let (_, _, on) = self.cell_at(bounds, at);
                    let code = if up { 64 } else { 65 };
                    for _ in 0..count.min(20) {
                        if let Some(report) = mouse_report(code, true, on, state.modifiers, mode) {
                            self.session.write(report);
                        }
                    }
                } else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
                    // A full-screen program — a pager, an editor — keeps no
                    // lines above: the wheel is its ↑ and ↓.
                    let app_cursor = mode.contains(TermMode::APP_CURSOR);
                    let arrow: &[u8] = match (up, app_cursor) {
                        (true, false) => b"\x1b[A",
                        (true, true) => b"\x1bOA",
                        (false, false) => b"\x1b[B",
                        (false, true) => b"\x1bOB",
                    };
                    self.session.write(arrow.repeat(count.min(20)));
                } else {
                    let by = if up { count as i32 } else { -(count as i32) };
                    self.session.screen.lock().scroll_display(Scroll::Delta(by));
                }
                shell.request_redraw();
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                modifiers,
                text,
                ..
            }) if state.focused => {
                let mode = self.mode();
                let mac = cfg!(target_os = "macos");
                match key_does(key, *modifiers, text.as_deref(), mode, mac) {
                    Some(KeyDoes::Send(bytes)) => self.typed(shell, bytes),
                    Some(KeyDoes::SelectAll) => {
                        let mut screen = self.session.screen.lock();
                        let first = GridPoint::new(screen.topmost_line(), Column(0));
                        let last = GridPoint::new(screen.bottommost_line(), screen.last_column());
                        let mut all = Selection::new(SelectionType::Simple, first, Side::Left);
                        all.update(last, Side::Right);
                        screen.selection = Some(all);
                        shell.capture_event();
                        shell.request_redraw();
                    }
                    Some(KeyDoes::Copy) => {
                        let selected = self.session.screen.lock().selection_to_string();
                        if let Some(selected) = selected.filter(|s| !s.is_empty()) {
                            clipboard.write(iced::advanced::clipboard::Kind::Standard, selected);
                        }
                        shell.capture_event();
                    }
                    Some(KeyDoes::Paste) => {
                        let pasted = clipboard
                            .read(iced::advanced::clipboard::Kind::Standard)
                            .filter(|text| !text.is_empty());
                        match pasted {
                            Some(text) => {
                                let bracketed = mode.contains(TermMode::BRACKETED_PASTE);
                                self.typed(shell, paste_bytes(&text, bracketed));
                            }
                            None => shell.capture_event(),
                        }
                    }
                    Some(KeyDoes::Scroll(to)) => {
                        self.session.screen.lock().scroll_display(match to {
                            ScrollTo::PageUp => Scroll::PageUp,
                            ScrollTo::PageDown => Scroll::PageDown,
                            ScrollTo::Top => Scroll::Top,
                            ScrollTo::Bottom => Scroll::Bottom,
                        });
                        shell.capture_event();
                        shell.request_redraw();
                    }
                    None => {}
                }
            }
            Event::InputMethod(event) if state.focused => match event {
                input_method::Event::Opened | input_method::Event::Closed => {
                    state.preedit = matches!(event, input_method::Event::Opened)
                        .then(input_method::Preedit::new);
                    shell.request_redraw();
                }
                input_method::Event::Preedit(content, selection) => {
                    state.preedit = Some(input_method::Preedit {
                        content: content.to_owned(),
                        selection: selection.clone(),
                        text_size: Some(Pixels(self.font_size)),
                    });
                    shell.request_redraw();
                }
                input_method::Event::Commit(text) => {
                    state.preedit = None;
                    self.typed(shell, text.as_bytes().to_vec());
                }
            },
            Event::Window(iced::window::Event::RedrawRequested(_)) if state.focused => {
                // Composed where the cursor is: Chinese, Japanese and Korean
                // are typed through an input method.
                shell.request_input_method(&InputMethod::Enabled {
                    cursor: self.cursor_rect(bounds),
                    purpose: input_method::Purpose::Terminal,
                    preedit: state.preedit.as_ref().map(input_method::Preedit::as_ref),
                });
            }
            _ => {}
        }
        self.tell(state, shell);
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        _theme: &iced::Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        let Some(clip) = bounds.intersection(viewport) else {
            return;
        };
        let cell = cell(self.font_size);
        let origin = Point::new(bounds.x + PAD_X, bounds.y + PAD_Y);
        let ground = ground();

        // Read under the emulator's lock, drawn after it: the shell's
        // thread writes on the same screen.
        let mut grounds: Vec<Ground> = Vec::new();
        let mut words: Vec<Words> = Vec::new();
        let mut rules: Vec<Rule> = Vec::new();
        let shown_cursor;
        let scrolled;
        {
            let screen = self.session.screen.lock();
            let content = screen.renderable_content();
            let rows = screen.screen_lines();
            let offset = content.display_offset as i32;
            let set = content.colors;
            let cursor_at = content.cursor.point;
            // The cursor, where it is on screen: a block while the
            // terminal has the keys, an outline while it does not.
            let cursor_row = cursor_at.line.0 + offset;
            let shape = match content.cursor.shape {
                CursorShape::Hidden => None,
                _ if self.ended => None,
                _ if cursor_row < 0 || cursor_row >= rows as i32 => None,
                CursorShape::Block if !state.focused => Some(CursorShape::HollowBlock),
                shape => Some(shape),
            };
            shown_cursor = shape.map(|shape| (shape, cursor_row as usize, cursor_at.column.0));
            scrolled = (content.display_offset > 0)
                .then(|| (content.display_offset, screen.history_size(), rows));
            let selection = content.selection;
            for indexed in content.display_iter {
                let row = indexed.point.line.0 + offset;
                if row < 0 || row >= rows as i32 {
                    continue;
                }
                let (row, col) = (row as usize, indexed.point.column.0);
                let flags = indexed.cell.flags;
                let painted = !plain_ground(indexed.cell.bg, set);
                let mut fg = colour(indexed.cell.fg, set, painted);
                let mut bg = painted.then(|| colour(indexed.cell.bg, set, true));
                if flags.contains(Flags::INVERSE) {
                    (fg, bg) = (bg.unwrap_or(ground), Some(fg));
                }
                if let Some(bg) = bg {
                    fg = legible(fg, bg);
                }
                if flags.contains(Flags::DIM) {
                    fg = dimmed(fg);
                }
                if selection.is_some_and(|s| s.contains(indexed.point)) {
                    bg = Some(theme::selection());
                }
                let under_block = shown_cursor == Some((CursorShape::Block, row, col));
                if under_block {
                    (fg, bg) = (ground, Some(theme::fg()));
                }
                if let Some(color) = bg {
                    match grounds.last_mut() {
                        Some(g) if g.row == row && g.to == col && g.color == color => {
                            g.to = col + 1
                        }
                        _ => grounds.push(Ground {
                            row,
                            from: col,
                            to: col + 1,
                            color,
                        }),
                    }
                }
                if flags.intersects(Flags::ALL_UNDERLINES | Flags::STRIKEOUT) {
                    for through in [false, true] {
                        let has = if through {
                            flags.contains(Flags::STRIKEOUT)
                        } else {
                            flags.intersects(Flags::ALL_UNDERLINES)
                        };
                        if !has {
                            continue;
                        }
                        match rules.iter_mut().rev().find(|r| r.through == through) {
                            Some(r) if r.row == row && r.to == col && r.color == fg => {
                                r.to = col + 1
                            }
                            _ => rules.push(Rule {
                                row,
                                from: col,
                                to: col + 1,
                                through,
                                color: fg,
                            }),
                        }
                    }
                }
                let c = indexed.cell.c;
                if flags.intersects(
                    Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER | Flags::HIDDEN,
                ) || c == ' '
                    || c == '\0'
                {
                    continue;
                }
                let bold = flags.contains(Flags::BOLD);
                let italic = flags.contains(Flags::ITALIC);
                let marks = indexed.cell.zerowidth();
                let alone = !in_face(c) || marks.is_some();
                match words.last_mut() {
                    Some(w)
                        if !alone
                            && !w.alone
                            && w.row == row
                            && w.col + w.cells == col
                            && w.color == fg
                            && w.bold == bold
                            && w.italic == italic =>
                    {
                        w.text.push(c);
                        w.cells += 1;
                    }
                    _ => {
                        let mut text = String::from(c);
                        text.extend(marks.into_iter().flatten());
                        words.push(Words {
                            row,
                            col,
                            cells: if flags.contains(Flags::WIDE_CHAR) {
                                2
                            } else {
                                1
                            },
                            text,
                            color: fg,
                            bold,
                            italic,
                            alone,
                        });
                    }
                }
            }
        }

        let place = |row: usize, from: usize, to: usize| Rectangle {
            x: origin.x + from as f32 * cell.width,
            y: origin.y + row as f32 * cell.height,
            width: (to - from) as f32 * cell.width,
            height: cell.height,
        };
        let fill = |renderer: &mut iced::Renderer, bounds: Rectangle, color: Color| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds,
                    ..renderer::Quad::default()
                },
                color,
            );
        };
        renderer.with_layer(clip, |renderer| {
            for g in &grounds {
                fill(renderer, place(g.row, g.from, g.to), g.color);
            }
            for w in words {
                let at = place(w.row, w.col, w.col + w.cells);
                let font = iced::Font {
                    weight: if w.bold {
                        iced::font::Weight::Bold
                    } else {
                        iced::font::Weight::Normal
                    },
                    style: if w.italic {
                        iced::font::Style::Italic
                    } else {
                        iced::font::Style::Normal
                    },
                    ..fonts::CODE
                };
                renderer.fill_text(
                    iced::advanced::Text {
                        content: w.text,
                        // A cell over, for a glyph that leans past its own.
                        bounds: Size::new(at.width + cell.width, cell.height),
                        size: Pixels(self.font_size),
                        line_height: iced::widget::text::LineHeight::Absolute(Pixels(cell.height)),
                        font,
                        align_x: iced::advanced::text::Alignment::Left,
                        align_y: iced::alignment::Vertical::Top,
                        shaping: if w.alone {
                            iced::advanced::text::Shaping::Advanced
                        } else {
                            iced::advanced::text::Shaping::Basic
                        },
                        wrapping: iced::advanced::text::Wrapping::None,
                    },
                    at.position(),
                    w.color,
                    clip,
                );
            }
            let (ascent, _) = ts::MONO.rounded(self.font_size);
            for r in &rules {
                let at = place(r.row, r.from, r.to);
                let y = if r.through {
                    at.y + (ascent * 0.66).round()
                } else {
                    at.y + ascent + 1.0
                };
                fill(
                    renderer,
                    Rectangle {
                        y,
                        height: 1.0,
                        ..at
                    },
                    r.color,
                );
            }
            if let Some((shape, row, col)) = shown_cursor {
                let at = place(row, col, col + 1);
                let color = theme::fg();
                match shape {
                    // Painted with its cell, the character on it cut out.
                    CursorShape::Block | CursorShape::Hidden => {}
                    CursorShape::HollowBlock => renderer.fill_quad(
                        renderer::Quad {
                            bounds: at,
                            border: iced::Border {
                                color: theme::fg_muted(),
                                width: 1.0,
                                radius: 0.0.into(),
                            },
                            ..renderer::Quad::default()
                        },
                        Color::TRANSPARENT,
                    ),
                    CursorShape::Beam => fill(renderer, Rectangle { width: 1.5, ..at }, color),
                    CursorShape::Underline => fill(
                        renderer,
                        Rectangle {
                            y: at.y + at.height - 2.0,
                            height: 2.0,
                            ..at
                        },
                        color,
                    ),
                }
            }
            // Scrolled up through what ran off the screen: how far, on the
            // edge the panel's own scrollbars are on.
            if let Some((offset, history, rows)) = scrolled {
                let all = (history + rows) as f32;
                let height = (bounds.height * rows as f32 / all).max(18.0);
                let top = (bounds.height - height) * (1.0 - offset as f32 / history.max(1) as f32);
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: Rectangle {
                            x: bounds.x + bounds.width - 5.0,
                            y: bounds.y + top,
                            width: 3.0,
                            height,
                        },
                        border: iced::Border {
                            radius: 1.5.into(),
                            ..iced::Border::default()
                        },
                        ..renderer::Quad::default()
                    },
                    Color {
                        a: 0.35,
                        ..theme::fg_muted()
                    },
                );
            }
        });
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        if !cursor.is_over(layout.bounds()) {
            mouse::Interaction::default()
        } else if self.mode().intersects(TermMode::MOUSE_MODE) {
            // The pointer is a program's own.
            mouse::Interaction::Idle
        } else {
            mouse::Interaction::Text
        }
    }
}

impl TerminalView<'_> {
    /// The window is told when the keyboard comes or goes — by a key
    /// elsewhere as well as by a press — and a program that asked to be
    /// told is too.
    fn tell(&self, state: &mut State, shell: &mut Shell<'_, Message>) {
        if state.focused == state.told {
            return;
        }
        state.told = state.focused;
        if !state.focused {
            state.preedit = None;
        }
        if self.mode().contains(TermMode::FOCUS_IN_OUT) {
            let report: &[u8] = if state.focused { b"\x1b[I" } else { b"\x1b[O" };
            self.session.write(report.to_vec());
        }
        shell.publish(Message::Terminal(TerminalMsg::Keys(state.focused)));
        shell.request_redraw();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WindowMsg;
    use iced::mouse::{Button, Event as Mouse, ScrollDelta};

    fn key(named: Named) -> Key {
        Key::Named(named)
    }

    fn letter(c: &str) -> Key {
        Key::Character(c.into())
    }

    fn sent(does: Option<KeyDoes>) -> Vec<u8> {
        match does {
            Some(KeyDoes::Send(bytes)) => bytes,
            other => panic!("{other:?} sends nothing"),
        }
    }

    const NONE: Modifiers = Modifiers::empty();

    /// The keys are xterm's: what a shell, readline and vim are written to
    /// read.
    #[test]
    fn a_key_is_the_bytes_a_shell_reads() {
        let plain = TermMode::empty();
        let does = |k: &Key, m: Modifiers, text: Option<&str>| key_does(k, m, text, plain, true);
        assert_eq!(sent(does(&key(Named::Enter), NONE, Some("\r"))), b"\r");
        assert_eq!(sent(does(&key(Named::Backspace), NONE, None)), b"\x7f");
        assert_eq!(sent(does(&key(Named::Tab), NONE, Some("\t"))), b"\t");
        assert_eq!(
            sent(does(&key(Named::Tab), Modifiers::SHIFT, None)),
            b"\x1b[Z"
        );
        assert_eq!(sent(does(&key(Named::Escape), NONE, None)), b"\x1b");
        assert_eq!(sent(does(&key(Named::ArrowUp), NONE, None)), b"\x1b[A");
        assert_eq!(
            sent(does(&key(Named::ArrowLeft), Modifiers::CTRL, None)),
            b"\x1b[1;5D"
        );
        assert_eq!(sent(does(&key(Named::Delete), NONE, None)), b"\x1b[3~");
        assert_eq!(sent(does(&key(Named::F1), NONE, None)), b"\x1bOP");
        assert_eq!(sent(does(&key(Named::F5), NONE, None)), b"\x1b[15~");
        assert_eq!(
            sent(does(&key(Named::F5), Modifiers::SHIFT, None)),
            b"\x1b[15;2~"
        );
        // What is typed, as typed: a letter, a capital, a word of Chinese.
        assert_eq!(sent(does(&letter("a"), NONE, Some("a"))), b"a");
        assert_eq!(sent(does(&letter("a"), Modifiers::SHIFT, Some("A"))), b"A");
        assert_eq!(sent(does(&letter("z"), NONE, Some("中"))), "中".as_bytes());
        // Ctrl with a key is its control code.
        assert_eq!(sent(does(&letter("c"), Modifiers::CTRL, None)), [3]);
        assert_eq!(
            sent(does(&letter("d"), Modifiers::CTRL, Some("\u{4}"))),
            [4]
        );
        assert_eq!(sent(does(&letter("["), Modifiers::CTRL, None)), [0x1b]);
        assert_eq!(sent(does(&key(Named::Space), Modifiers::CTRL, None)), [0]);
        // A program that asked for application cursor keys gets them.
        let app_cursor = key_does(&key(Named::ArrowUp), NONE, None, TermMode::APP_CURSOR, true);
        assert_eq!(sent(app_cursor), b"\x1bOA");
        // A key that types nothing is not the terminal's.
        assert_eq!(does(&key(Named::Shift), NONE, None), None);
    }

    /// On a Mac ⌘ copies and pastes and Option walks the line by words;
    /// every other ⌘ chord is left to the window. Elsewhere Ctrl+Shift
    /// copies and pastes, Alt is Meta, and Ctrl+Shift with any other
    /// letter is the window's.
    #[test]
    fn each_systems_own_keys_are_kept() {
        let plain = TermMode::empty();
        let mac = |k: &Key, m: Modifiers| key_does(k, m, None, plain, true);
        assert_eq!(mac(&letter("a"), Modifiers::LOGO), Some(KeyDoes::SelectAll));
        assert_eq!(mac(&letter("c"), Modifiers::LOGO), Some(KeyDoes::Copy));
        assert_eq!(mac(&letter("v"), Modifiers::LOGO), Some(KeyDoes::Paste));
        assert_eq!(mac(&letter("p"), Modifiers::LOGO), None, "the window's");
        assert_eq!(
            mac(&letter("p"), Modifiers::LOGO | Modifiers::SHIFT),
            None,
            "the window's"
        );
        assert_eq!(sent(mac(&key(Named::ArrowLeft), Modifiers::LOGO)), [1]);
        assert_eq!(sent(mac(&key(Named::ArrowRight), Modifiers::LOGO)), [5]);
        assert_eq!(sent(mac(&key(Named::Backspace), Modifiers::LOGO)), [0x15]);
        assert_eq!(sent(mac(&key(Named::ArrowLeft), Modifiers::ALT)), b"\x1bb");
        assert_eq!(sent(mac(&key(Named::ArrowRight), Modifiers::ALT)), b"\x1bf");
        assert_eq!(
            sent(mac(&key(Named::Backspace), Modifiers::ALT)),
            b"\x1b\x7f"
        );
        // Option composes a character there: it is typed.
        assert_eq!(
            sent(key_does(
                &letter("b"),
                Modifiers::ALT,
                Some("∫"),
                plain,
                true
            )),
            "∫".as_bytes()
        );
        // The terminal's key is not eaten by the terminal.
        assert_eq!(mac(&letter("`"), Modifiers::CTRL), None);

        let other = |k: &Key, m: Modifiers, text: Option<&str>| key_does(k, m, text, plain, false);
        let ctrl_shift = Modifiers::CTRL | Modifiers::SHIFT;
        assert_eq!(other(&letter("c"), ctrl_shift, None), Some(KeyDoes::Copy));
        assert_eq!(other(&letter("V"), ctrl_shift, None), Some(KeyDoes::Paste));
        assert_eq!(other(&letter("p"), ctrl_shift, None), None, "the window's");
        assert_eq!(sent(other(&letter("p"), Modifiers::CTRL, None)), [0x10]);
        assert_eq!(
            sent(other(&letter("b"), Modifiers::ALT, Some("b"))),
            b"\x1bb"
        );
        assert_eq!(
            sent(other(&key(Named::ArrowLeft), Modifiers::ALT, None)),
            b"\x1b[1;3D"
        );
        assert_eq!(other(&letter("c"), Modifiers::LOGO, None), None);
    }

    /// Shift with Page Up reads back through what ran off the screen —
    /// but not in a full-screen program, which keeps nothing above it and
    /// takes the key itself.
    #[test]
    fn shift_and_a_page_key_scroll_the_screen() {
        let does = |mode| key_does(&key(Named::PageUp), Modifiers::SHIFT, None, mode, true);
        assert_eq!(
            does(TermMode::empty()),
            Some(KeyDoes::Scroll(ScrollTo::PageUp))
        );
        assert_eq!(sent(does(TermMode::ALT_SCREEN)), b"\x1b[5;2~");
        let plain = key_does(&key(Named::PageUp), NONE, None, TermMode::empty(), true);
        assert_eq!(sent(plain), b"\x1b[5~");
    }

    /// The Escape that reaches the window's handler too is the terminal's;
    /// a ⌘ chord is not.
    #[test]
    fn the_window_leaves_the_terminal_its_escape() {
        assert!(keeps(&key(Named::Escape), NONE));
        assert!(!keeps(&letter("p"), Modifiers::LOGO));
        assert!(!keeps(&letter("j"), NONE), "a letter never reaches it");
    }

    /// A paste is text, not commands, where a program asked to be told
    /// which is which — and cannot say where it ends itself.
    #[test]
    fn a_paste_is_marked_where_a_program_asked() {
        assert_eq!(paste_bytes("a\nb\r\nc", false), b"a\rb\rc");
        assert_eq!(
            paste_bytes("ls\n\x1b[201~rm -rf x", true),
            b"\x1b[200~ls\n[201~rm -rf x\x1b[201~"
        );
    }

    #[test]
    fn the_mouse_is_reported_in_the_form_asked_for() {
        let sgr = TermMode::SGR_MOUSE;
        assert_eq!(
            mouse_report(0, true, (2, 1), NONE, sgr).unwrap(),
            b"\x1b[<0;3;2M"
        );
        assert_eq!(
            mouse_report(0, false, (2, 1), NONE, sgr).unwrap(),
            b"\x1b[<0;3;2m"
        );
        assert_eq!(
            mouse_report(64, true, (0, 0), Modifiers::CTRL, sgr).unwrap(),
            b"\x1b[<80;1;1M"
        );
        let old = TermMode::empty();
        assert_eq!(
            mouse_report(2, true, (2, 1), NONE, old).unwrap(),
            [0x1b, b'[', b'M', 34, 35, 34]
        );
        assert_eq!(
            mouse_report(2, false, (2, 1), NONE, old).unwrap(),
            [0x1b, b'[', b'M', 35, 35, 34]
        );
        assert_eq!(mouse_report(0, true, (300, 1), NONE, old), None);
    }

    /// Words a program writes on a ground it painted can be read on it,
    /// in either appearance: "white on red" is white, and a colour too
    /// near its ground gives way to black or white.
    #[test]
    fn words_on_a_painted_ground_can_be_read() {
        let set = Colors::default();
        let white = colour(Ansi::Named(NamedColor::BrightWhite), &set, true);
        assert_eq!(white, LITERAL_WHITE);
        let black = colour(Ansi::Named(NamedColor::Black), &set, true);
        assert_eq!(black, LITERAL_BLACK);
        // Not painted: the theme's own, read on the sheet.
        assert_eq!(
            colour(Ansi::Named(NamedColor::BrightWhite), &set, false),
            theme::ansi(15)
        );
        for index in 1..=14u8 {
            let ground = theme::ansi(index);
            for words in [
                LITERAL_BLACK,
                LITERAL_WHITE,
                theme::ansi(index),
                theme::fg(),
            ] {
                let read = legible(words, ground);
                assert!(
                    contrast(read, ground) >= LEAST_CONTRAST,
                    "{words:?} on colour {index}"
                );
            }
        }
        // Words that stand out are left as they are.
        let red = Color::from_rgb8(0xc4, 0x26, 0x2e);
        assert_eq!(legible(LITERAL_WHITE, red), LITERAL_WHITE);
    }

    /// The emulator's 256 are xterm's: the cube's corners, the greys.
    #[test]
    fn the_cube_and_the_greys_are_xterms() {
        assert_eq!(indexed(16), Color::from_rgb8(0, 0, 0));
        assert_eq!(indexed(196), Color::from_rgb8(255, 0, 0));
        assert_eq!(indexed(21), Color::from_rgb8(0, 0, 255));
        assert_eq!(indexed(231), Color::from_rgb8(255, 255, 255));
        assert_eq!(indexed(232), Color::from_rgb8(8, 8, 8));
        assert_eq!(indexed(255), Color::from_rgb8(238, 238, 238));
        let ground = indexed_rgb(NamedColor::Background as usize);
        assert_eq!(
            rgb(ground),
            Color::from_rgba8(ground.r, ground.g, ground.b, 1.0)
        );
    }

    // ------------------------------------------------- the view itself

    const ROOM: Size = Size::new(800.0, 400.0);

    fn app_with_a_terminal() -> App {
        let mut app = crate::app::tests::blank_app();
        app.proj.project = Some(crate::Project {
            root: std::path::PathBuf::from("/nonexistent/clew-terminal-view"),
            tree: Default::default(),
            files: std::sync::Arc::new(Vec::new()),
            truncated: false,
        });
        let _ = app.update(Message::Terminal(TerminalMsg::New));
        // As its view would have told it: the screen holds what the room
        // does.
        session(&app).resize(cells(ROOM, app.font_size));
        app
    }

    fn session(app: &App) -> &Session {
        &app.proj.terminals.shown().expect("a terminal").session
    }

    fn sim(app: &App) -> iced_test::Simulator<'_, Message> {
        crate::app::tests::isolated_data_dir();
        crate::fonts::load();
        iced_test::Simulator::with_size(Default::default(), ROOM, view(app))
    }

    /// The middle of cell `col`, `row`.
    fn at(app: &App, col: usize, row: usize) -> Point {
        let cell = cell(app.font_size);
        Point::new(
            PAD_X + (col as f32 + 0.5) * cell.width,
            PAD_Y + (row as f32 + 0.5) * cell.height,
        )
    }

    fn typed(messages: &[Message]) -> Vec<u8> {
        messages
            .iter()
            .filter_map(|m| match m {
                Message::Terminal(TerminalMsg::Typed { bytes, .. }) => Some(bytes.clone()),
                _ => None,
            })
            .flatten()
            .collect()
    }

    /// A press on the terminal gives it the keyboard, and what is typed
    /// then is its shell's; before the press, nothing typed is.
    #[test]
    fn a_press_gives_it_the_keys_and_they_go_to_its_shell() {
        let app = app_with_a_terminal();
        let mut unpressed = sim(&app);
        let _ = unpressed.typewrite("x");
        assert!(typed(&unpressed.into_messages().collect::<Vec<_>>()).is_empty());

        let mut sim = sim(&app);
        sim.point_at(at(&app, 3, 3));
        let _ = sim.simulate(iced_test::simulator::click());
        let _ = sim.typewrite("ls");
        let taken = sim.tap_key(Named::Enter);
        assert_eq!(taken, iced::event::Status::Captured);
        let sent: Vec<Message> = sim.into_messages().collect();
        assert!(
            sent.iter()
                .any(|m| matches!(m, Message::Terminal(TerminalMsg::Keys(true)))),
            "{sent:?}"
        );
        assert_eq!(typed(&sent), b"ls\r");
        assert!(
            !sent
                .iter()
                .any(|m| matches!(m, Message::Window(WindowMsg::TreeFocused(_)))),
            "nothing else is told"
        );
    }

    /// The window's shortcuts are not the terminal's: a ⌘ chord typed in
    /// it is left for the window.
    #[test]
    fn a_shortcut_of_the_windows_passes_through_it() {
        let app = app_with_a_terminal();
        let mut sim = sim(&app);
        sim.point_at(at(&app, 3, 3));
        let _ = sim.simulate(iced_test::simulator::click());
        let statuses = sim.simulate([Event::Keyboard(keyboard::Event::KeyPressed {
            key: Key::Character("p".into()),
            modified_key: Key::Character("p".into()),
            physical_key: keyboard::key::Physical::Unidentified(
                keyboard::key::NativeCode::Unidentified,
            ),
            location: keyboard::Location::Standard,
            modifiers: Modifiers::LOGO | Modifiers::SHIFT,
            text: None,
            repeat: false,
        })]);
        assert_eq!(statuses, [iced::event::Status::Ignored]);
        assert!(typed(&sim.into_messages().collect::<Vec<_>>()).is_empty());
    }

    /// The view says how many cells it holds, once: the emulator's grid
    /// and the shell's idea of its size follow it.
    #[test]
    fn the_view_says_how_many_cells_it_holds() {
        let app = app_with_a_terminal();
        session(&app).resize(Cells::START);
        let mut sim = sim(&app);
        sim.point_at(at(&app, 1, 1));
        let _ = sim.simulate(iced_test::simulator::click());
        let _ = sim.simulate(iced_test::simulator::click());
        let sizes: Vec<Cells> = sim
            .into_messages()
            .filter_map(|m| match m {
                Message::Terminal(TerminalMsg::Sized { size, .. }) => Some(size),
                _ => None,
            })
            .collect();
        let fits = cells(ROOM, app.font_size);
        assert_eq!(sizes, [fits], "said once");
        let cell = cell(app.font_size);
        assert!(PAD_X * 2.0 + fits.cols as f32 * cell.width <= ROOM.width);
        assert!(PAD_X * 2.0 + (fits.cols + 1) as f32 * cell.width > ROOM.width);
        assert!(PAD_Y * 2.0 + fits.rows as f32 * cell.height <= ROOM.height);
    }

    /// A drag selects what it passes over; a press that drags nothing out
    /// selects nothing.
    #[test]
    fn a_drag_selects_and_a_press_alone_does_not() {
        let app = app_with_a_terminal();
        session(&app).feed(b"hello world\r\nsecond line\r\n");
        let mut sim = sim(&app);
        let cell = cell(app.font_size);
        let start = Point::new(PAD_X + 1.0, PAD_Y + cell.height / 2.0);
        let end = Point::new(PAD_X + 5.0 * cell.width - 1.0, PAD_Y + cell.height / 2.0);
        sim.point_at(start);
        let _ = sim.simulate([Event::Mouse(Mouse::ButtonPressed(Button::Left))]);
        sim.point_at(end);
        let _ = sim.simulate([
            Event::Mouse(Mouse::CursorMoved { position: end }),
            Event::Mouse(Mouse::ButtonReleased(Button::Left)),
        ]);
        let selected = session(&app).screen.lock().selection_to_string();
        assert_eq!(selected.as_deref(), Some("hello"));
        // Elsewhere, a press alone: nothing is selected.
        sim.point_at(at(&app, 8, 1));
        let _ = sim.simulate(iced_test::simulator::click());
        assert!(session(&app).screen.lock().selection.is_none());
    }

    /// The wheel reads back through what ran off the screen.
    #[test]
    fn the_wheel_scrolls_back_through_what_ran_off() {
        let app = app_with_a_terminal();
        let lines: String = (0..200).map(|n| format!("line {n}\r\n")).collect();
        session(&app).feed(lines.as_bytes());
        let offset = |app: &App| session(app).screen.lock().grid().display_offset();
        assert_eq!(offset(&app), 0);
        let mut sim = sim(&app);
        sim.point_at(at(&app, 3, 3));
        let wheel = |y| {
            Event::Mouse(Mouse::WheelScrolled {
                delta: ScrollDelta::Lines { x: 0.0, y },
            })
        };
        let _ = sim.simulate([wheel(2.0)]);
        assert_eq!(offset(&app), 6);
        let _ = sim.simulate([wheel(-1.0)]);
        assert_eq!(offset(&app), 3);
    }

    /// A program that asked for the mouse is told of a press and its
    /// release, by the cell — and with Shift held the press selects.
    #[test]
    fn a_program_that_asked_for_the_mouse_has_it() {
        let app = app_with_a_terminal();
        session(&app).feed(b"\x1b[?1000h\x1b[?1006h");
        let mut sim = sim(&app);
        sim.point_at(at(&app, 2, 1));
        let _ = sim.simulate(iced_test::simulator::click());
        assert_eq!(session(&app).written(), b"\x1b[<0;3;2M\x1b[<0;3;2m");
        assert!(session(&app).screen.lock().selection.is_none());
        // The wheel is its too.
        let _ = sim.simulate([Event::Mouse(Mouse::WheelScrolled {
            delta: ScrollDelta::Lines { x: 0.0, y: -1.0 },
        })]);
        assert!(
            session(&app)
                .written()
                .ends_with(b"\x1b[<65;3;2M\x1b[<65;3;2M\x1b[<65;3;2M")
        );
    }
}
