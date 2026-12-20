//! The customizable command keymap.
//!
//! clew's *command* shortcuts (the chords that carry ⌘/⌥/⌃, e.g. ⌘P to open a
//! file) are rebindable and persist in the **global** `config.toml` under a
//! `[keymap]` section, alongside `[llm]`. Only bindings that differ from the
//! defaults are written, so the defaults can evolve without stale overrides.
//!
//! The modal single-key reading motions (Vim-style `h`/`j`/`k`/`l`, `gg`, `za`,
//! …) are intentionally NOT part of this keymap: they carry no modifier, are
//! matched separately in `handle_key`, and are shown read-only in the panel.
//!
//! This table is also the single source of the menu bar's command items. Every
//! [`Action`] declares where it sits in the menu ([`Action::menu`]);
//! `crate::macos::menu` builds those items from the LIVE keymap. So a rebind
//! moves the menu's key equivalent with it (the old chord stops firing), and
//! adding an action here is all it takes for it to appear in the menu. The
//! menu's own commands that are not actions (Quit, Close Window, …) own their
//! chords too; [`MENU_RESERVED`] lists them so [`Keymap::conflict`] refuses a
//! binding AppKit would swallow first.
//!
//! What an action DOES has one home: `App::run_command_action`, which can look
//! at the app's state first (Explain All cancels a running pass; ⌘C in the
//! finder copies its text). The key handler calls it for a chord it sees
//! (`EditorMsg::KeyPressed`), and the menu sends
//! `Message::Editor(EditorMsg::RunAction(action))` — handled by that same
//! function — for a click on the action's item and for a chord AppKit matched
//! as the item's key equivalent. So a click, a menu-owned chord and a chord
//! the key handler sees can never disagree, and no action has to keep its
//! chord away from the menu.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use iced::keyboard::{Key, Modifiers, key::Named};

use crate::{tr, tr_noop};

/// A rebindable command action. The `id` is the stable config key; the order in
/// [`Action::ALL`] is the display order in the shortcuts panel and, within each
/// [`MenuSection`], in the menu bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    OpenFile,
    OpenSymbol,
    ProjectSearch,
    FindInFile,
    SelectAll,
    CopySelection,
    /// The note at the caret's line, written or changed. (Its chord was
    /// Toggle Bookmark's: a bookmark was a note with nothing written.)
    AddNote,
    GotoLine,
    /// The code info of the word at the caret — its docs, its type, the
    /// diagnostic on it — as the pointer resting there shows it; pressed
    /// again, put away.
    ShowInfo,
    ToggleSplit,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    GoBack,
    GoForward,
    TraceValue,
    /// Fake Run on the definition the caret is in (`app::fakerun`): the
    /// model works its run out, and shows what it returns.
    FakeRun,
    /// Fake Debug: the same, stepped through from its first line.
    FakeDebug,
    ToggleAsk,
    /// Run the program without the debugger (`noDebug`).
    Run,
    StartDebug,
    /// Run the one test the cursor is in, without the debugger: a Rust
    /// test through Cargo, a Python one by pytest.
    RunTest,
    /// Debug the one test the cursor is in.
    DebugTest,
    /// The bottom panel's terminal: shown and given the keyboard (one is
    /// opened where there is none), and put away again from inside it.
    Terminal,
    CallGraph,
    ImportGraph,
    TypeGraph,
    ProjectMaps,
    ExplainAll,
    ToggleDiff,
    TimeTravel,
    Walkthrough,
    LspServers,
    Shortcuts,
    CommandPalette,
    /// A code on every control on screen, to press it by (`ui::jump`).
    Jump,
    Voice,
    Overview,
    /// The architecture page (`app::archpage`).
    Architecture,
    /// The roadmap page (`app::roadpage`).
    Roadmap,
    Stats,
    /// The weak spots page (`app::weakspots`).
    WeakSpots,
    Glossary,
    SetUpProject,
    Tutorial,
}

impl Action {
    pub const ALL: [Action; 45] = [
        Action::OpenFile,
        Action::OpenSymbol,
        Action::ProjectSearch,
        Action::FindInFile,
        Action::SelectAll,
        Action::CopySelection,
        Action::AddNote,
        Action::GotoLine,
        Action::ShowInfo,
        Action::ToggleSplit,
        Action::ZoomIn,
        Action::ZoomOut,
        Action::ZoomReset,
        Action::GoBack,
        Action::GoForward,
        Action::TraceValue,
        Action::FakeRun,
        Action::FakeDebug,
        Action::ToggleAsk,
        Action::Run,
        Action::StartDebug,
        Action::RunTest,
        Action::DebugTest,
        Action::Terminal,
        Action::CallGraph,
        Action::ImportGraph,
        Action::TypeGraph,
        Action::ProjectMaps,
        Action::ExplainAll,
        Action::ToggleDiff,
        Action::TimeTravel,
        Action::Walkthrough,
        Action::LspServers,
        Action::Shortcuts,
        Action::CommandPalette,
        Action::Jump,
        Action::Voice,
        Action::Overview,
        Action::Architecture,
        Action::Roadmap,
        Action::Stats,
        Action::WeakSpots,
        Action::Glossary,
        Action::SetUpProject,
        Action::Tutorial,
    ];

    /// Stable identifier used as the TOML key. Never change these.
    pub fn id(self) -> &'static str {
        match self {
            Action::OpenFile => "open_file",
            Action::OpenSymbol => "open_symbol",
            Action::ProjectSearch => "project_search",
            Action::FindInFile => "find_in_file",
            Action::SelectAll => "select_all",
            Action::CopySelection => "copy_selection",
            Action::AddNote => "add_note",
            Action::GotoLine => "goto_line",
            Action::ShowInfo => "show_info",
            Action::ToggleSplit => "toggle_split",
            Action::ZoomIn => "zoom_in",
            Action::ZoomOut => "zoom_out",
            Action::ZoomReset => "zoom_reset",
            Action::GoBack => "go_back",
            Action::GoForward => "go_forward",
            Action::ToggleAsk => "toggle_ask",
            Action::Run => "run",
            Action::StartDebug => "start_debug",
            Action::RunTest => "run_test",
            Action::DebugTest => "debug_test",
            Action::Terminal => "terminal",
            Action::CallGraph => "call_graph",
            Action::TypeGraph => "type_graph",
            Action::ProjectMaps => "project_maps",
            Action::ImportGraph => "import_graph",
            Action::ExplainAll => "explain_all",
            Action::ToggleDiff => "toggle_diff",
            Action::TimeTravel => "time_travel",
            Action::Walkthrough => "walkthrough",
            Action::LspServers => "lsp_servers",
            Action::TraceValue => "trace_value",
            Action::FakeRun => "fake_run",
            Action::FakeDebug => "fake_debug",
            Action::Shortcuts => "shortcuts",
            Action::CommandPalette => "command_palette",
            Action::Jump => "jump",
            Action::Voice => "voice",
            Action::Overview => "overview",
            Action::Architecture => "architecture",
            Action::Roadmap => "roadmap",
            Action::Stats => "stats",
            Action::WeakSpots => "weak_spots",
            Action::Glossary => "glossary",
            Action::SetUpProject => "set_up_project",
            Action::Tutorial => "tutorial",
        }
    }

    pub fn from_id(s: &str) -> Option<Action> {
        // A keymap written when a note on a line was a bookmark keeps its
        // chord.
        if s == "toggle_bookmark" {
            return Some(Action::AddNote);
        }
        Action::ALL.into_iter().find(|a| a.id() == s)
    }

    /// Human-readable label for the shortcuts panel, in the reader's
    /// language: only ever shown.
    pub fn label(self) -> &'static str {
        match self {
            Action::OpenFile => tr!("Go to File"),
            Action::OpenSymbol => tr!("Go to Symbol"),
            Action::ProjectSearch => tr!("Search Text"),
            Action::FindInFile => tr!("Find in File"),
            Action::SelectAll => tr!("Select All"),
            Action::CopySelection => tr!("Copy"),
            Action::AddNote => tr!("Add Note"),
            Action::GotoLine => tr!("Go to Line"),
            Action::ShowInfo => tr!("Show Info"),
            Action::ToggleSplit => tr!("Split View"),
            Action::ZoomIn => tr!("Zoom In"),
            Action::ZoomOut => tr!("Zoom Out"),
            Action::ZoomReset => tr!("Actual Size"),
            Action::GoBack => tr!("Back"),
            Action::GoForward => tr!("Forward"),
            Action::TraceValue => tr!("Value Flow"),
            Action::FakeRun => tr!("Fake Run"),
            Action::FakeDebug => tr!("Fake Debug"),
            Action::ToggleAsk => tr!("Ask"),
            Action::Run => tr!("Run"),
            Action::StartDebug => tr!("Debug"),
            Action::RunTest => tr!("Run Test"),
            Action::DebugTest => tr!("Debug Test"),
            Action::Terminal => tr!("Terminal"),
            Action::CallGraph => tr!("Call Graph"),
            Action::ImportGraph => tr!("Import Graph"),
            Action::TypeGraph => tr!("Type Graph"),
            Action::ProjectMaps => tr!("Project Graphs"),
            Action::ExplainAll => tr!("Explain All"),
            Action::ToggleDiff => tr!("Diff with Last Commit"),
            Action::TimeTravel => tr!("Time Travel"),
            Action::Walkthrough => tr!("Walkthroughs"),
            Action::LspServers => tr!("Language Servers"),
            Action::Shortcuts => tr!("Keyboard Shortcuts"),
            Action::CommandPalette => tr!("Command Palette"),
            Action::Jump => tr!("Jump to a Control"),
            Action::Voice => tr!("Talk"),
            Action::Overview => tr!("Overview"),
            Action::Architecture => tr!("Architecture"),
            Action::Roadmap => tr!("Roadmap"),
            Action::Stats => tr!("Code Statistics"),
            Action::WeakSpots => tr!("Weak Spots"),
            Action::Glossary => tr!("Glossary"),
            Action::SetUpProject => tr!("Set Up Project"),
            Action::Tutorial => tr!("Tutorial"),
        }
    }

    /// Where the action appears in the menu bar, and under which title.
    ///
    /// Exhaustive on purpose: a new action cannot be added without deciding
    /// where the menu shows it, and once decided the menu picks it up with no
    /// edit to `crate::macos::menu`.
    pub fn menu(self) -> MenuPlacement {
        let at = |section, title| MenuPlacement { section, title };
        match self {
            Action::SelectAll => at(MenuSection::Edit, tr_noop!("Select All")),
            Action::CopySelection => at(MenuSection::Edit, tr_noop!("Copy")),
            Action::FindInFile => at(MenuSection::Edit, tr_noop!("Find…")),
            Action::ProjectSearch => at(MenuSection::Edit, tr_noop!("Search Text…")),
            Action::ToggleSplit => at(MenuSection::View, tr_noop!("Split View")),
            Action::ZoomIn => at(MenuSection::View, tr_noop!("Zoom In")),
            Action::ZoomOut => at(MenuSection::View, tr_noop!("Zoom Out")),
            Action::ZoomReset => at(MenuSection::View, tr_noop!("Actual Size")),
            Action::GoBack => at(MenuSection::Go, tr_noop!("Back")),
            Action::GoForward => at(MenuSection::Go, tr_noop!("Forward")),
            Action::OpenFile => at(MenuSection::Go, tr_noop!("Go to File…")),
            Action::OpenSymbol => at(MenuSection::Go, tr_noop!("Go to Symbol…")),
            Action::GotoLine => at(MenuSection::Go, tr_noop!("Go to Line…")),
            Action::ShowInfo => at(MenuSection::Go, tr_noop!("Show Info")),
            Action::AddNote => at(MenuSection::Edit, tr_noop!("Add Note…")),
            Action::TraceValue => at(MenuSection::Go, tr_noop!("Value Flow")),
            // The four ways to run it, each by its plain name: "Run
            // Without Debugging" and "Start Debugging" said what the pair
            // beside them already did, and a "…" after the fake ones was a
            // mark of the menu bar's on a button's tip.
            Action::FakeRun => at(MenuSection::Tools, tr_noop!("Fake Run")),
            Action::FakeDebug => at(MenuSection::Tools, tr_noop!("Fake Debug")),
            Action::ToggleAsk => at(MenuSection::Tools, tr_noop!("Ask")),
            Action::Run => at(MenuSection::Tools, tr_noop!("Run")),
            Action::StartDebug => at(MenuSection::Tools, tr_noop!("Debug")),
            Action::RunTest => at(MenuSection::Tools, tr_noop!("Run Test")),
            Action::DebugTest => at(MenuSection::Tools, tr_noop!("Debug Test")),
            Action::Terminal => at(MenuSection::View, tr_noop!("Terminal")),
            Action::CallGraph => at(MenuSection::Tools, tr_noop!("Call Graph")),
            Action::ImportGraph => at(MenuSection::Tools, tr_noop!("Import Graph")),
            Action::TypeGraph => at(MenuSection::Tools, tr_noop!("Type Graph")),
            Action::ProjectMaps => at(MenuSection::Tools, tr_noop!("Project Graphs")),
            // It opens its cost sheet first: "…", as the Overview's button
            // has it.
            Action::ExplainAll => at(MenuSection::Tools, tr_noop!("Explain All")),
            Action::ToggleDiff => at(MenuSection::Tools, tr_noop!("Diff with Last Commit")),
            Action::TimeTravel => at(MenuSection::Tools, tr_noop!("Time Travel")),
            Action::Walkthrough => at(MenuSection::Tools, tr_noop!("Walkthroughs")),
            Action::LspServers => at(MenuSection::View, tr_noop!("Language Servers…")),
            Action::Shortcuts => at(MenuSection::View, tr_noop!("Keyboard Shortcuts…")),
            Action::CommandPalette => at(MenuSection::View, tr_noop!("Command Palette…")),
            Action::Jump => at(MenuSection::Go, tr_noop!("Jump to a Control")),
            Action::Voice => at(MenuSection::Tools, tr_noop!("Talk")),
            Action::Overview => at(MenuSection::Tools, tr_noop!("Overview")),
            Action::Architecture => at(MenuSection::Tools, tr_noop!("Architecture")),
            Action::Roadmap => at(MenuSection::Tools, tr_noop!("Roadmap")),
            Action::Stats => at(MenuSection::Tools, tr_noop!("Code Statistics")),
            Action::WeakSpots => at(MenuSection::Tools, tr_noop!("Weak Spots")),
            Action::Glossary => at(MenuSection::Tools, tr_noop!("Glossary")),
            Action::SetUpProject => at(MenuSection::Tools, tr_noop!("Set Up Project")),
            Action::Tutorial => at(MenuSection::View, tr_noop!("Tutorial")),
        }
    }

    pub fn default_chord(self) -> Chord {
        match self {
            Action::OpenFile => Chord::cmd('p'),
            Action::OpenSymbol => Chord::cmd('t'),
            Action::ProjectSearch => Chord::cmd_shift('f'),
            Action::FindInFile => Chord::cmd('f'),
            Action::SelectAll => Chord::cmd('a'),
            Action::CopySelection => Chord::cmd('c'),
            Action::AddNote => Chord::cmd('d'),
            Action::GotoLine => Chord::cmd('l'),
            // Info: the first letter free of the reading keys, as VS Code's
            // "show hover" (⌘K ⌘I) starts.
            Action::ShowInfo => Chord::cmd('k'),
            Action::ToggleSplit => Chord::cmd('\\'),
            Action::ZoomIn => Chord::cmd('='),
            Action::ZoomOut => Chord::cmd('-'),
            Action::ZoomReset => Chord::cmd('0'),
            Action::GoBack => Chord::alt_key(KeyRef::Left),
            Action::GoForward => Chord::alt_key(KeyRef::Right),
            // The feature panels share ⌘⇧ + a mnemonic letter; none collides
            // with a chord above or with one the menu bar owns (see
            // `MENU_RESERVED`).
            Action::ToggleAsk => Chord::cmd_shift('a'),
            Action::StartDebug => Chord::cmd_shift('d'),
            Action::CallGraph => Chord::cmd_shift('c'),
            Action::ImportGraph => Chord::cmd_shift('i'),
            Action::TypeGraph => Chord::cmd_shift('t'),
            Action::ProjectMaps => Chord::cmd_shift('m'),
            Action::ExplainAll => Chord::cmd_shift('e'),
            Action::ToggleDiff => Chord::cmd_shift('g'),
            Action::TimeTravel => Chord::cmd_shift('h'),
            Action::Walkthrough => Chord::cmd_shift('j'),
            Action::LspServers => Chord::cmd_shift('l'),
            Action::TraceValue => Chord::cmd_shift('v'),
            // Fake run: eXecute it on paper; fake debug: hunt the Bug on
            // paper.
            Action::FakeRun => Chord::cmd_shift('x'),
            Action::FakeDebug => Chord::cmd_shift('b'),
            // Run, as Xcode's ⌘R: the program, without the debugger.
            Action::Run => Chord::cmd('r'),
            // Test, as Xcode's ⌘U; debugged, ⌘⇧K (the letter beside it
            // left free).
            Action::RunTest => Chord::cmd('u'),
            Action::DebugTest => Chord::cmd_shift('k'),
            // Ctrl+`, as the editors that have a terminal open theirs: on a
            // Mac the Control key itself, ⌘` being the system's way round
            // an app's windows.
            Action::Terminal => Chord {
                cmd: !MAC_KEYS,
                ctrl: MAC_KEYS,
                alt: false,
                shift: false,
                key: KeyRef::Char('`'),
            },
            Action::Shortcuts => Chord::cmd('/'),
            Action::CommandPalette => Chord::cmd_shift('p'),
            Action::Jump => Chord::cmd('j'),
            // "Speak". Pressed again — or a pause once something was said —
            // it stops listening.
            Action::Voice => Chord::cmd_shift('s'),
            // The rest of the strip's tools, so every one has a chord:
            // Overview, the Numbers, glossarY, setting up to Read it,
            // tUtorial.
            Action::Overview => Chord::cmd_shift('o'),
            // Its Blueprint: how it is put together.
            Action::Architecture => Chord::cmd('b'),
            // The waY through it.
            Action::Roadmap => Chord::cmd('y'),
            Action::Stats => Chord::cmd_shift('n'),
            // Where the Issues are likely to be.
            Action::WeakSpots => Chord::cmd('i'),
            Action::Glossary => Chord::cmd_shift('y'),
            Action::SetUpProject => Chord::cmd_shift('r'),
            Action::Tutorial => Chord::cmd_shift('u'),
        }
    }
}

/// What stands between an action's two shortcuts where a list shows both
/// ([`Keymap::shown`]); a key cap shows each as its own keys either side.
pub(crate) const CAPS_OR: &str = " / ";

/// A chord other editors use for an action, taken as that action while no
/// action of the keymap is bound to it: Ctrl+G is Go to Line in VS Code,
/// JetBrains and Sublime, and did nothing here — and gave no sign — where
/// Go to Line is ⌘L. Not on macOS, where ⌘G is Find Next.
pub fn alias_for(chord: &Chord) -> Option<Action> {
    (!MAC_KEYS && *chord == Chord::cmd('g')).then_some(Action::GotoLine)
}

/// Whether shortcuts are spelled the Mac's way (`⇧⌘P`) rather than in words
/// (`Ctrl+Shift+P`, Windows and Linux).
pub const MAC_KEYS: bool = cfg!(target_os = "macos");

/// `text` with every shortcut in it written the Mac's way (`⌘P`, `⇧⌘F`,
/// `⌥←`) spelled the way this platform spells shortcuts: unchanged on macOS,
/// `Ctrl+P`, `Ctrl+Shift+F`, `Alt+←` on Windows and Linux — the same words,
/// in the same order, as [`Chord::caps`]. The modifiers are read off a run
/// of the symbols, the key is the character after it.
pub fn local_keys(text: &str) -> String {
    if MAC_KEYS {
        return text.to_string();
    }
    let modifier = |c: &char| matches!(c, '⌘' | '⌃' | '⌥' | '⇧');
    let mut out = String::with_capacity(text.len() + 16);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if !modifier(&c) {
            out.push(c);
            continue;
        }
        let (mut ctrl, mut alt, mut shift) = (false, false, false);
        let mut at = Some(c);
        while let Some(m) = at {
            match m {
                '⌥' => alt = true,
                '⇧' => shift = true,
                _ => ctrl = true,
            }
            at = chars.next_if(modifier);
        }
        let mut parts: Vec<String> = Vec::new();
        if ctrl {
            parts.push("Ctrl".into());
        }
        if alt {
            parts.push("Alt".into());
        }
        if shift {
            parts.push("Shift".into());
        }
        if let Some(key) = chars.next_if(|k| !k.is_whitespace()) {
            parts.push(key.to_uppercase().collect());
        }
        out.push_str(&parts.join("+"));
    }
    out
}

/// A top-level menu that holds keymap actions, in menu-bar order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MenuSection {
    Edit,
    /// How the window shows what it shows: split, zoom, and the pages that
    /// set how things look and are run.
    View,
    /// What opens a tool on the code: Ask, the debugger, the graphs and
    /// maps, Explain All, the diff, Time Travel, walkthroughs, voice. Under
    /// View they were mixed in with zoom and split.
    Tools,
    Go,
}

impl MenuSection {
    pub const ALL: [MenuSection; 4] = [
        MenuSection::Edit,
        MenuSection::View,
        MenuSection::Tools,
        MenuSection::Go,
    ];

    /// The menu's title, in the reader's language: only ever shown.
    pub fn title(self) -> &'static str {
        match self {
            MenuSection::Edit => tr!("Edit"),
            MenuSection::View => tr!("View"),
            MenuSection::Tools => tr!("Tools"),
            MenuSection::Go => tr!("Go"),
        }
    }
}

/// Where an action's menu item lives: which menu, and the item's title there
/// (menu titles follow macOS conventions, so they differ from [`Action::label`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuPlacement {
    pub section: MenuSection,
    /// In English, whatever the interface speaks: the command palette runs
    /// an action by it and the menu finds its item by it. Shown through
    /// [`MenuPlacement::shown`].
    pub title: &'static str,
}

impl MenuPlacement {
    /// The title in the reader's language, as the menu shows it.
    pub fn shown(&self) -> &'static str {
        crate::i18n::lookup(self.title)
    }
}

/// Chords the menu bar owns for its own commands, which are not keymap actions.
///
/// AppKit matches a menu item's key equivalent before the key event ever
/// reaches clew, so an action bound to one of these could never fire; the
/// rebind UI refuses them through [`Keymap::conflict`]. `crate::macos::menu`
/// takes these items' key equivalents from this same list, so the two cannot
/// drift apart.
///
/// The titles are in English, whatever the interface speaks: the menu finds
/// its items' chords by them. They are shown through `crate::i18n::lookup`.
pub const MENU_RESERVED: [(Chord, &str); 7] = [
    (Chord::cmd('q'), tr_noop!("Quit Clew")),
    (Chord::cmd('w'), tr_noop!("Close Window")),
    (Chord::cmd('n'), tr_noop!("New Window")),
    (Chord::cmd('o'), tr_noop!("Open Folder…")),
    (Chord::cmd(','), tr_noop!("Settings…")),
    (Chord::cmd('h'), tr_noop!("Hide Clew")),
    (Chord::cmd('m'), tr_noop!("Minimize")),
];

/// The key part of a chord, normalized so equal chords compare equal:
/// letters are lowercased and `+` is folded to `=` (both come from the same
/// physical key).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyRef {
    Char(char),
    Left,
    Right,
    Up,
    Down,
}

impl KeyRef {
    fn config_token(self) -> String {
        match self {
            KeyRef::Char(c) => c.to_string(),
            KeyRef::Left => "left".into(),
            KeyRef::Right => "right".into(),
            KeyRef::Up => "up".into(),
            KeyRef::Down => "down".into(),
        }
    }

    /// A display symbol for the key cap.
    fn cap(self) -> String {
        match self {
            KeyRef::Char(c) => c.to_ascii_uppercase().to_string(),
            KeyRef::Left => "←".into(),
            KeyRef::Right => "→".into(),
            KeyRef::Up => "↑".into(),
            KeyRef::Down => "↓".into(),
        }
    }

    /// The string AppKit expects as an `NSMenuItem` key equivalent: the
    /// unshifted character, or the private-use function-key code point for an
    /// arrow (`NSUpArrowFunctionKey` = U+F700 … `NSRightArrowFunctionKey` =
    /// U+F703).
    pub fn menu_key(self) -> String {
        match self {
            KeyRef::Char(c) => c.to_string(),
            KeyRef::Up => '\u{F700}'.to_string(),
            KeyRef::Down => '\u{F701}'.to_string(),
            KeyRef::Left => '\u{F702}'.to_string(),
            KeyRef::Right => '\u{F703}'.to_string(),
        }
    }
}

/// A modifier + key combination.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chord {
    pub cmd: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub key: KeyRef,
}

/// ⌘-chords a focused text field consumes for editing. AppKit must never own
/// one as a menu key equivalent: it would take the chord before the field saw
/// it, so ⌘C in the search box would copy the code selection instead.
const TEXT_EDITING: [Chord; 6] = [
    Chord::cmd('c'),
    Chord::cmd('x'),
    Chord::cmd('v'),
    Chord::cmd('a'),
    Chord::cmd('z'),
    Chord::cmd_shift('z'),
];

impl Chord {
    /// ⌘ + `c`.
    pub const fn cmd(c: char) -> Chord {
        Chord {
            cmd: true,
            ctrl: false,
            alt: false,
            shift: false,
            key: KeyRef::Char(c),
        }
    }

    /// ⌘⇧ + `c`.
    pub const fn cmd_shift(c: char) -> Chord {
        Chord {
            cmd: true,
            ctrl: false,
            alt: false,
            shift: true,
            key: KeyRef::Char(c),
        }
    }

    /// ⌥ + `key`.
    pub const fn alt_key(key: KeyRef) -> Chord {
        Chord {
            cmd: false,
            ctrl: false,
            alt: true,
            shift: false,
            key,
        }
    }

    /// Build a chord from a live key event, or `None` for keys clew cannot bind
    /// (only letters/symbols and the four arrows are supported).
    pub fn from_event(key: &Key, mods: Modifiers) -> Option<Chord> {
        let mut shift = mods.shift();
        let key = match key.as_ref() {
            Key::Character(c) => {
                let ch = c.chars().next()?.to_ascii_lowercase();
                // `+` and `=` share a physical key; fold so ⌘+ and ⌘= are one.
                // On a US layout `+` IS Shift+=, and the event carries that
                // Shift: folded with it, the press became ⌘⇧= and matched
                // nothing. The Shift was spent producing `+`.
                if ch == '+' {
                    shift = false;
                    KeyRef::Char('=')
                } else {
                    KeyRef::Char(ch)
                }
            }
            Key::Named(Named::ArrowLeft) => KeyRef::Left,
            Key::Named(Named::ArrowRight) => KeyRef::Right,
            Key::Named(Named::ArrowUp) => KeyRef::Up,
            Key::Named(Named::ArrowDown) => KeyRef::Down,
            _ => return None,
        };
        Some(Chord {
            cmd: mods.command(),
            // Off macOS, `command()` IS Control: counting it as ⌃ as well made
            // Ctrl+P read as ⌘⌃P, which no shortcut is.
            ctrl: mods.control() && cfg!(target_os = "macos"),
            alt: mods.alt(),
            shift,
            key,
        })
    }

    /// Whether the chord carries a command-style modifier (⌘/⌥/⌃). A bare or
    /// shift-only chord is not a valid command binding (it would collide with
    /// the reading motions and text input), so rebinding rejects it.
    pub fn is_command(&self) -> bool {
        self.cmd || self.ctrl || self.alt
    }

    /// Whether the menu bar may own this chord as a key equivalent.
    ///
    /// Only ⌘-chords, and not the ones text fields need: the text-editing
    /// chords above, and ⌘ + an arrow (line start/end, document start/end in
    /// a field). ⌥- and ⌃-chords are word motion and the Emacs-style bindings
    /// of every macOS text field. A chord that is not menu-safe still works as
    /// a binding — the in-app key handler dispatches it whenever no text field
    /// consumed the key — and its menu item stays click-only.
    pub fn menu_safe(&self) -> bool {
        self.cmd && matches!(self.key, KeyRef::Char(_)) && !TEXT_EDITING.contains(self)
    }

    /// Parse a `"cmd+shift+f"` string — from config, or the key a plugin
    /// asks for in its `plugin.toml`; `None` if malformed.
    pub fn parse(s: &str) -> Option<Chord> {
        let mut chord = Chord {
            cmd: false,
            ctrl: false,
            alt: false,
            shift: false,
            key: KeyRef::Char(' '),
        };
        let mut key = None;
        for part in s.split('+') {
            match part.trim().to_ascii_lowercase().as_str() {
                "cmd" | "super" | "meta" => chord.cmd = true,
                "ctrl" | "control" => chord.ctrl = true,
                "alt" | "option" | "opt" => chord.alt = true,
                "shift" => chord.shift = true,
                "left" => key = Some(KeyRef::Left),
                "right" => key = Some(KeyRef::Right),
                "up" => key = Some(KeyRef::Up),
                "down" => key = Some(KeyRef::Down),
                other if other.chars().count() == 1 => {
                    key = Some(KeyRef::Char(other.chars().next().unwrap()))
                }
                _ => return None,
            }
        }
        chord.key = key?;
        Some(chord)
    }

    /// Serialize to a `"cmd+shift+f"` config string.
    fn to_config(self) -> String {
        let mut parts = Vec::new();
        if self.cmd {
            parts.push("cmd".to_string());
        }
        if self.ctrl {
            parts.push("ctrl".to_string());
        }
        if self.alt {
            parts.push("alt".to_string());
        }
        if self.shift {
            parts.push("shift".to_string());
        }
        parts.push(self.key.config_token());
        parts.join("+")
    }

    /// Pretty key-cap string for the UI, e.g. `⌘⇧F` or `⌥←`.
    pub fn caps(self) -> String {
        // Windows and Linux spell a shortcut in words, ⌘ being Ctrl there
        // (`Modifiers::command`).
        if !MAC_KEYS {
            let mut parts: Vec<String> = Vec::new();
            if self.cmd || self.ctrl {
                parts.push("Ctrl".into());
            }
            if self.alt {
                parts.push("Alt".into());
            }
            if self.shift {
                parts.push("Shift".into());
            }
            parts.push(self.key.cap());
            return parts.join("+");
        }
        let mut s = String::new();
        if self.ctrl {
            s.push('⌃');
        }
        if self.alt {
            s.push('⌥');
        }
        if self.shift {
            s.push('⇧');
        }
        if self.cmd {
            s.push('⌘');
        }
        s.push_str(&self.key.cap());
        s
    }
}

/// What a chord is already taken by, when a rebind would collide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Conflict {
    /// Another rebindable action.
    Action(Action),
    /// One of the menu bar's own commands (see [`MENU_RESERVED`]).
    Menu(&'static str),
}

impl Conflict {
    /// What to name in the "Already used by …" notice, in the reader's
    /// language.
    pub fn label(self) -> &'static str {
        match self {
            Conflict::Action(a) => a.label(),
            Conflict::Menu(title) => crate::i18n::lookup(title),
        }
    }
}

/// What new keys are being taken for, on the Shortcuts page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rebind {
    /// A command of Clew's own.
    Action(Action),
    /// A plugin's command, by its [`plugin_name`].
    Plugin(String),
}

/// Hands every keymap value a distinct stamp, so a window can tell that its
/// keymap changed (or was replaced) across an update by comparing two numbers.
static NEXT_STAMP: AtomicU64 = AtomicU64::new(1);

fn next_stamp() -> u64 {
    NEXT_STAMP.fetch_add(1, Ordering::Relaxed)
}

/// The full set of command bindings (defaults with overrides applied).
#[derive(Debug, Clone)]
pub struct Keymap {
    bindings: HashMap<Action, Chord>,
    /// The reader's own keys for plugins' commands, each by its plugin's id
    /// and its own ([`plugin_name`]). The key a plugin asks for is in its
    /// `plugin.toml`, not here ([`Keymap::plugin_chords`]).
    plugin: std::collections::BTreeMap<String, Chord>,
    /// Changes on every mutation; see [`Keymap::stamp`].
    stamp: u64,
}

/// How `[keymap]` names an entry that is a plugin command's, before its
/// [`plugin_name`]: no id of an [`Action`] has a colon.
const PLUGIN_ENTRY: &str = "plugin:";

/// A plugin's command as the keymap names it: its plugin's id and its own,
/// neither of which has a `/`.
pub fn plugin_name(plugin: &str, command: &str) -> String {
    format!("{plugin}/{command}")
}

impl Keymap {
    pub fn defaults() -> Keymap {
        Keymap {
            bindings: Action::ALL
                .into_iter()
                .map(|a| (a, a.default_chord()))
                .collect(),
            plugin: std::collections::BTreeMap::new(),
            stamp: next_stamp(),
        }
    }

    /// Load defaults, then apply any `[keymap]` overrides from `config.toml`.
    pub fn load() -> Keymap {
        let mut km = Keymap::defaults();
        if let Some(keymap) = clew_core::globalconfig::section("keymap").as_ref() {
            km.apply_overrides(keymap);
        }
        km
    }

    /// Apply `[keymap]` entries, skipping any the rebind UI would have refused.
    ///
    /// `config.toml` is hand-editable, so an entry can bind a chord the menu
    /// owns (it would never fire, and the menu would carry the key equivalent
    /// twice) or one another action already has (only one of the two could
    /// ever run). Those entries keep the action's default and are reported,
    /// instead of silently shadowing each other.
    ///
    /// The collisions are judged on the FINAL bindings, every override
    /// applied: the rebind UI accepts moving one action off its default and
    /// then giving that chord to another, and judging each entry against the
    /// half-built map — where the first action still held its default —
    /// refused the second rebind on every load, so the next save erased it.
    fn apply_overrides(&mut self, section: &toml::Table) {
        for (id, val) in section {
            // A plugin command's: kept whatever plugins are installed now —
            // whether it holds is judged where the commands are known
            // ([`Keymap::plugin_chords`]).
            if let Some(name) = id.strip_prefix(PLUGIN_ENTRY) {
                match val.as_str().and_then(Chord::parse) {
                    Some(chord) if chord.is_command() => {
                        self.plugin.insert(name.to_string(), chord);
                    }
                    _ => eprintln!("[clew] keymap: ignoring malformed entry `{id}`"),
                }
                continue;
            }
            let (Some(action), Some(chord)) =
                (Action::from_id(id), val.as_str().and_then(Chord::parse))
            else {
                eprintln!("[clew] keymap: ignoring unknown or malformed entry `{id}`");
                continue;
            };
            if !chord.is_command() {
                eprintln!("[clew] keymap: `{id}` needs ⌘, ⌥ or ⌃ — keeping the default");
                continue;
            }
            if let Some(Conflict::Menu(title)) = self.conflict(&chord, action) {
                eprintln!(
                    "[clew] keymap: `{id}` = {} is the menu's “{title}” — keeping the default",
                    chord.caps(),
                );
                continue;
            }
            self.bindings.insert(action, chord);
        }
        // Then, while two actions share a chord, an override among them goes
        // back to its default — never a default holder, which every one of
        // them can only collide with by an override's doing. Each pass reverts
        // at least one override, so this ends.
        loop {
            let shared = Action::ALL.into_iter().find_map(|a| {
                let chord = self.bindings[&a];
                let holders: Vec<Action> = Action::ALL
                    .into_iter()
                    .filter(|b| self.bindings[b] == chord)
                    .collect();
                (holders.len() > 1).then_some(holders)
            });
            let Some(holders) = shared else {
                break;
            };
            let overridden: Vec<Action> = holders
                .iter()
                .copied()
                .filter(|&a| self.is_overridden(a))
                .collect();
            // Two overrides and no default holder: the first keeps it.
            let keep = holders.iter().copied().find(|&a| !self.is_overridden(a));
            for action in overridden
                .into_iter()
                .filter(|&a| Some(a) != keep)
                .skip(usize::from(keep.is_none()))
            {
                eprintln!(
                    "[clew] keymap: `{}` = {} is already used by another shortcut — keeping the default",
                    action.id(),
                    self.bindings[&action].caps(),
                );
                self.bindings.insert(action, action.default_chord());
            }
        }
        self.stamp = next_stamp();
    }

    pub fn chord(&self, action: Action) -> Chord {
        self.bindings[&action]
    }

    /// Identifies this keymap's current content: it changes on every rebind or
    /// reset, and two independently loaded keymaps never share one. The shell
    /// compares it across a window's update to learn that the bindings changed
    /// (then rebuilds the menu and hands the new bindings to the other
    /// windows) without comparing the maps themselves on every message.
    pub fn stamp(&self) -> u64 {
        self.stamp
    }

    /// The chord other editors use for `action` that reaches it here too
    /// (`alias_for`), while no action is bound to it: Ctrl+G for Go to
    /// Line. It worked, and no list of keys said so.
    pub fn alias(&self, action: Action) -> Option<Chord> {
        let g = Chord::cmd('g');
        (alias_for(&g) == Some(action) && self.action_for(&g).is_none()).then_some(g)
    }

    /// `action`'s keys as lists say them: its chord, and the one other
    /// editors use for it where that reaches it too ("Ctrl+L / Ctrl+G").
    pub fn shown(&self, action: Action) -> String {
        let own = self.chord(action).caps();
        match self.alias(action) {
            Some(alias) => format!("{own}{CAPS_OR}{}", alias.caps()),
            None => own,
        }
    }

    /// The action currently bound to `chord`, if any.
    pub fn action_for(&self, chord: &Chord) -> Option<Action> {
        self.bindings
            .iter()
            .find(|(_, c)| *c == chord)
            .map(|(a, _)| *a)
    }

    /// What `chord` is already used by — another action, or a command the menu
    /// bar owns — if binding it to `except` would collide.
    pub fn conflict(&self, chord: &Chord, except: Action) -> Option<Conflict> {
        if let Some((_, title)) = MENU_RESERVED.iter().find(|(c, _)| c == chord) {
            return Some(Conflict::Menu(title));
        }
        self.bindings
            .iter()
            .find(|(a, c)| **a != except && *c == chord)
            .map(|(a, _)| Conflict::Action(*a))
    }

    /// What of Clew's own has `chord`: a command of the menu bar's, the
    /// action bound to it, or the one other editors use it for.
    pub fn holder(&self, chord: &Chord) -> Option<Conflict> {
        if let Some((_, title)) = MENU_RESERVED.iter().find(|(c, _)| c == chord) {
            return Some(Conflict::Menu(title));
        }
        self.action_for(chord)
            .or_else(|| alias_for(chord))
            .map(Conflict::Action)
    }

    pub fn is_overridden(&self, action: Action) -> bool {
        self.bindings[&action] != action.default_chord()
    }

    /// Whether any binding of Clew's own differs from its default. The
    /// plugins' are asked of what is installed (`App::any_key_changed`).
    pub fn any_overridden(&self) -> bool {
        Action::ALL.into_iter().any(|a| self.is_overridden(a))
    }

    /// The key the reader gave plugin command `name` ([`plugin_name`]).
    pub fn plugin_key(&self, name: &str) -> Option<Chord> {
        self.plugin.get(name).copied()
    }

    /// Give plugin command `name` the key `chord`.
    pub fn rebind_plugin(&mut self, name: &str, chord: Chord) {
        self.plugin.insert(name.to_string(), chord);
        self.stamp = next_stamp();
    }

    /// Plugin command `name` back on the key its plugin asks for.
    pub fn reset_plugin(&mut self, name: &str) {
        if self.plugin.remove(name).is_some() {
            self.stamp = next_stamp();
        }
    }

    /// Forget the keys the reader gave the commands of plugin `plugin`,
    /// removed. Whether there were any.
    pub fn forget_plugin(&mut self, plugin: &str) -> bool {
        let before = self.plugin.len();
        let its = format!("{plugin}/");
        self.plugin.retain(|name, _| !name.starts_with(&its));
        let forgot = self.plugin.len() != before;
        if forgot {
            self.stamp = next_stamp();
        }
        forgot
    }

    /// Whether a plugin's command may have `chord`: a command's chord
    /// (⌘, ⌥ or ⌃ in it) that nothing of Clew's has — no action, no chord
    /// other editors use for one, no command of the menu bar, no key a text
    /// field edits with. Not one with ⌃ off the Mac, where no key press
    /// is read as it ([`Chord::from_event`]).
    pub fn free_for_plugin(&self, chord: &Chord) -> bool {
        chord.is_command()
            && (MAC_KEYS || !chord.ctrl)
            && !TEXT_EDITING.contains(chord)
            && !MENU_RESERVED.iter().any(|(c, _)| c == chord)
            && self.action_for(chord).is_none()
            && alias_for(chord).is_none()
    }

    /// The key each of the plugins' `commands` has, in their order — each
    /// its name ([`plugin_name`]) and the key its plugin asks for: the
    /// reader's own for it, else its plugin's, where it is free
    /// ([`Keymap::free_for_plugin`]) and no command before it has it. The
    /// reader's choices are given first, so a plugin installed earlier
    /// does not take by default what another was given by hand.
    pub fn plugin_chords(&self, commands: &[(String, Option<Chord>)]) -> Vec<Option<Chord>> {
        let mut given: Vec<Option<Chord>> = vec![None; commands.len()];
        let give = |at: usize, chord: Chord, given: &mut Vec<Option<Chord>>| {
            if self.free_for_plugin(&chord) && !given.contains(&Some(chord)) {
                given[at] = Some(chord);
            }
        };
        for (at, (name, _)) in commands.iter().enumerate() {
            if let Some(chord) = self.plugin_key(name) {
                give(at, chord, &mut given);
            }
        }
        for (at, (name, asked)) in commands.iter().enumerate() {
            // One the reader chose a key for is not put back on its
            // plugin's because that key was taken since.
            if let (None, Some(chord)) = (self.plugin_key(name), asked) {
                give(at, *chord, &mut given);
            }
        }
        given
    }

    pub fn rebind(&mut self, action: Action, chord: Chord) {
        self.bindings.insert(action, chord);
        self.stamp = next_stamp();
    }

    /// Put `action` back on its default chord — unless another action holds
    /// that chord now (rebound onto it after `action` moved away), which is
    /// returned instead: resetting anyway bound two actions to one chord, and
    /// which of them a key press then ran was up to the map's order.
    pub fn reset(&mut self, action: Action) -> Result<(), Conflict> {
        if let Some(other) = self.conflict(&action.default_chord(), action) {
            return Err(other);
        }
        self.bindings.insert(action, action.default_chord());
        self.stamp = next_stamp();
        Ok(())
    }

    pub fn reset_all(&mut self) {
        // `defaults()` draws a fresh stamp, so this counts as a change too.
        *self = Keymap::defaults();
    }

    /// Persist overrides to the global `config.toml`, preserving everything
    /// else in it (see `clew_core::globalconfig`) — in `[keymap]` too: an
    /// entry for an action this clew has no name for, or of keys it cannot
    /// read, is a later clew's.
    pub fn save(&self) -> Result<(), String> {
        let read_here = |id: &str, keys: &toml::Value| {
            (id.starts_with(PLUGIN_ENTRY) || Action::from_id(id).is_some())
                && keys.as_str().and_then(Chord::parse).is_some()
        };
        clew_core::globalconfig::edit(|root| {
            let mut section = match root.remove("keymap") {
                Some(toml::Value::Table(section)) => section,
                _ => toml::Table::new(),
            };
            section.retain(|id, keys| !read_here(id, keys));
            for action in Action::ALL {
                if self.is_overridden(action) {
                    section.insert(action.id().into(), self.chord(action).to_config().into());
                }
            }
            for (name, chord) in &self.plugin {
                section.insert(format!("{PLUGIN_ENTRY}{name}"), chord.to_config().into());
            }
            // Nothing in it: no section, rather than an empty one.
            if !section.is_empty() {
                root.insert("keymap".into(), section.into());
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A shortcut is spelled the platform's way, the same in prose as on
    /// a key cap: symbols on macOS, words elsewhere, Ctrl first.
    #[test]
    fn shortcuts_are_spelled_the_platforms_way() {
        let chord = Chord::cmd_shift('p');
        if MAC_KEYS {
            assert_eq!(chord.caps(), "⇧⌘P");
            assert_eq!(local_keys("press ⌘P"), "press ⌘P");
        } else {
            assert_eq!(chord.caps(), "Ctrl+Shift+P");
            assert_eq!(local_keys("⇧⌘P"), chord.caps());
            assert_eq!(
                local_keys("Press ⌘D to mark it."),
                "Press Ctrl+D to mark it."
            );
            assert_eq!(local_keys("⌥← and ⌘→"), "Alt+← and Ctrl+→");
            assert_eq!(local_keys("⌘\\ splits"), "Ctrl+\\ splits");
        }
    }

    #[test]
    fn chord_roundtrips_through_config() {
        for action in Action::ALL {
            let c = action.default_chord();
            assert_eq!(Chord::parse(&c.to_config()), Some(c), "{}", action.id());
        }
    }

    /// `+` and `=` are one physical key, and the live event is what is folded:
    /// a ⌘+ press and a ⌘= press must both reach the default zoom-in binding.
    /// On a US layout `+` is Shift+=, so the real ⌘+ event carries SHIFT as
    /// well — the case the fold used to miss (it produced ⌘⇧=, bound to
    /// nothing). A layout with a `+` key of its own sends it unshifted.
    #[test]
    fn plus_folds_to_equals() {
        let cmd = Modifiers::COMMAND;
        let equals = Chord::from_event(&Key::Character("=".into()), cmd).unwrap();
        for mods in [Modifiers::COMMAND | Modifiers::SHIFT, cmd] {
            let plus = Chord::from_event(&Key::Character("+".into()), mods).unwrap();
            assert_eq!(plus.key, KeyRef::Char('='));
            assert_eq!(plus, equals, "{mods:?}");
        }
        let km = Keymap::defaults();
        assert_eq!(km.action_for(&equals), Some(Action::ZoomIn));
        // Only the Shift that made the `+` is spent: other chords keep theirs.
        let find_all = Chord::from_event(
            &Key::Character("f".into()),
            Modifiers::COMMAND | Modifiers::SHIFT,
        )
        .unwrap();
        assert_eq!(km.action_for(&find_all), Some(Action::ProjectSearch));
        // Config spells it with `=` (a `+` cannot be written inside the
        // `+`-separated syntax at all), and that parses to the same chord.
        assert_eq!(Chord::parse("cmd+="), Some(equals));
    }

    #[test]
    fn defaults_have_no_conflicts() {
        let km = Keymap::defaults();
        for action in Action::ALL {
            assert_eq!(
                km.conflict(&km.chord(action), action),
                None,
                "{}",
                action.id()
            );
        }
    }

    /// `save` writes exactly the bindings that differ from the defaults — a
    /// default keymap writes no `[keymap]` section at all, and resetting the
    /// last override removes it again — and leaves the rest of `config.toml`
    /// as it was. What it writes loads back as the same bindings.
    #[test]
    fn only_overrides_are_saved() {
        let data = crate::app::tests::test_dir("keymap-save");
        std::fs::create_dir_all(&data).unwrap();
        let _env = crate::app::tests::data_dir_override(&data);
        let config = data.join("config.toml");
        std::fs::write(&config, "[llm]\nmodel = \"kept\"\n").unwrap();
        let read = || -> toml::Table {
            toml::from_str(&std::fs::read_to_string(&config).unwrap()).unwrap()
        };

        let mut km = Keymap::defaults();
        km.save().unwrap();
        let saved = read();
        assert!(!saved.contains_key("keymap"), "defaults write no section");

        km.rebind(Action::GotoLine, Chord::cmd('g'));
        km.save().unwrap();
        let saved = read();
        let section = saved["keymap"].as_table().unwrap();
        assert_eq!(section.len(), 1, "only the override: {section:?}");
        assert_eq!(section["goto_line"].as_str(), Some("cmd+g"));
        assert_eq!(saved["llm"]["model"].as_str(), Some("kept"));
        let loaded = Keymap::load();
        assert_eq!(loaded.chord(Action::GotoLine), Chord::cmd('g'));
        assert!(
            Action::ALL
                .into_iter()
                .filter(|a| *a != Action::GotoLine)
                .all(|a| !loaded.is_overridden(a))
        );

        km.reset(Action::GotoLine).unwrap();
        km.save().unwrap();
        let saved = read();
        assert!(
            !saved.contains_key("keymap"),
            "the last reset drops the section"
        );
        assert_eq!(saved["llm"]["model"].as_str(), Some("kept"));
    }

    /// What a later clew wrote in `[keymap]`, for an action of its own or in
    /// keys of a kind this one cannot read, is there when it comes back, until
    /// the action is given other keys here.
    #[test]
    fn a_later_clews_shortcuts_are_kept() {
        let data = crate::app::tests::test_dir("keymap-later");
        std::fs::create_dir_all(&data).unwrap();
        let _env = crate::app::tests::data_dir_override(&data);
        let config = data.join("config.toml");
        std::fs::write(
            &config,
            "[keymap]\nfold_all = \"cmd+k\"\ngoto_line = \"cmd+k cmd+g\"\nopen_file = \"cmd+shift+y\"\n",
        )
        .unwrap();
        let section = || -> toml::Table {
            let saved = std::fs::read_to_string(&config).unwrap();
            let saved: toml::Table = toml::from_str(&saved).unwrap();
            saved["keymap"].as_table().unwrap().clone()
        };
        let mut km = Keymap::load();
        km.reset(Action::OpenFile).unwrap();
        km.save().unwrap();
        let saved = section();
        assert_eq!(saved["fold_all"].as_str(), Some("cmd+k"));
        assert_eq!(saved["goto_line"].as_str(), Some("cmd+k cmd+g"));
        assert_eq!(
            saved.len(),
            2,
            "this clew's own is as it is here: {saved:?}"
        );
        km.rebind(Action::GotoLine, Chord::cmd('g'));
        km.save().unwrap();
        assert_eq!(section()["goto_line"].as_str(), Some("cmd+g"));
    }

    /// The menu bar's own commands take their chords before clew sees the key
    /// event, so an action bound to one would never run. The rebind UI names
    /// the owner instead of accepting it.
    #[test]
    fn a_chord_the_menu_owns_is_a_conflict() {
        let km = Keymap::defaults();
        for (chord, title) in MENU_RESERVED {
            assert_eq!(
                km.conflict(&chord, Action::GotoLine),
                Some(Conflict::Menu(title)),
                "{}",
                chord.caps()
            );
        }
        assert_eq!(
            km.conflict(&Chord::cmd('q'), Action::GotoLine)
                .map(Conflict::label),
            Some("Quit Clew")
        );
        // An action-owned chord still names the action.
        assert_eq!(
            km.conflict(&Chord::cmd('p'), Action::GotoLine),
            Some(Conflict::Action(Action::OpenFile))
        );
        // And rebinding an action to its own chord is not a conflict.
        assert_eq!(km.conflict(&Chord::cmd('p'), Action::OpenFile), None);
    }

    /// A hand-edited config can name a chord the rebind UI would refuse. It
    /// must not shadow the menu or another action: the entry is ignored and
    /// the action keeps its default.
    #[test]
    fn config_overrides_that_collide_are_ignored() {
        let mut km = Keymap::defaults();
        let table: toml::Table = toml::from_str(
            "goto_line = \"cmd+q\"\nopen_symbol = \"cmd+p\"\nzoom_in = \"j\"\n\
             toggle_split = \"cmd+shift+w\"\nnot_an_action = \"cmd+k\"\n",
        )
        .unwrap();
        km.apply_overrides(&table);
        assert_eq!(km.chord(Action::GotoLine), Action::GotoLine.default_chord());
        assert_eq!(
            km.chord(Action::OpenSymbol),
            Action::OpenSymbol.default_chord()
        );
        assert_eq!(km.chord(Action::ZoomIn), Action::ZoomIn.default_chord());
        // A clean override still applies.
        assert_eq!(km.chord(Action::ToggleSplit), Chord::cmd_shift('w'));
    }

    /// Only ⌘-chords outside the text-editing set may become key equivalents.
    #[test]
    fn menu_safety_keeps_text_editing_chords_with_text_fields() {
        assert!(Chord::cmd('p').menu_safe());
        assert!(Chord::cmd_shift('f').menu_safe());
        for editing in TEXT_EDITING {
            assert!(!editing.menu_safe(), "{}", editing.caps());
        }
        assert!(
            !Chord::alt_key(KeyRef::Left).menu_safe(),
            "⌥← is word motion"
        );
        let cmd_left = Chord {
            cmd: true,
            ..Chord::alt_key(KeyRef::Left)
        };
        assert!(!cmd_left.menu_safe(), "⌘← is line start in a text field");
        let ctrl_p = Chord {
            cmd: false,
            ctrl: true,
            ..Chord::cmd('p')
        };
        assert!(!ctrl_p.menu_safe(), "⌃P is a text-field motion");
    }

    /// Every mutation, and every fresh keymap, is visible as a stamp change —
    /// that is how the shell learns it has to rebuild the menu.
    /// What the rebind UI accepts loads back: an action moved off its default,
    /// then that chord given to another. Each entry used to be judged against
    /// the half-built map, where the first still held its default, so one of
    /// the two was refused on every load — and erased by the next save.
    #[test]
    fn a_chain_of_rebinds_loads_back_whatever_order_the_file_has() {
        let goto = Action::GotoLine.default_chord();
        let elsewhere = Chord {
            shift: true,
            ..Chord::cmd('w')
        };
        let mut ui = Keymap::defaults();
        assert!(ui.conflict(&elsewhere, Action::LspServers).is_none());
        ui.rebind(Action::LspServers, elsewhere);
        let lsp_default = Action::LspServers.default_chord();
        assert!(ui.conflict(&lsp_default, Action::GotoLine).is_none());
        ui.rebind(Action::GotoLine, lsp_default);

        let mut section = toml::Table::new();
        section.insert(Action::GotoLine.id().into(), lsp_default.to_config().into());
        section.insert(Action::LspServers.id().into(), elsewhere.to_config().into());
        let mut loaded = Keymap::defaults();
        loaded.apply_overrides(&section);
        assert_eq!(loaded.chord(Action::GotoLine), lsp_default);
        assert_eq!(loaded.chord(Action::LspServers), elsewhere);

        // A hand-edited collision still keeps the default holder's chord.
        let mut section = toml::Table::new();
        section.insert(Action::OpenSymbol.id().into(), goto.to_config().into());
        let mut loaded = Keymap::defaults();
        loaded.apply_overrides(&section);
        assert_eq!(loaded.chord(Action::GotoLine), goto);
        assert_eq!(
            loaded.chord(Action::OpenSymbol),
            Action::OpenSymbol.default_chord()
        );
    }

    /// Resetting an action whose default another action took since would
    /// bind both to one chord: it is refused, naming the holder.
    #[test]
    fn a_reset_onto_a_chord_another_action_took_is_refused() {
        let goto = Action::GotoLine.default_chord();
        let mut km = Keymap::defaults();
        km.rebind(Action::GotoLine, Chord::cmd('g'));
        km.rebind(Action::OpenSymbol, goto);
        assert_eq!(
            km.reset(Action::GotoLine),
            Err(Conflict::Action(Action::OpenSymbol))
        );
        assert_eq!(km.chord(Action::GotoLine), Chord::cmd('g'));
        assert_eq!(km.action_for(&goto), Some(Action::OpenSymbol));
    }

    #[test]
    fn stamps_change_with_every_mutation() {
        let mut km = Keymap::defaults();
        let first = km.stamp();
        km.rebind(Action::GotoLine, Chord::cmd('g'));
        let rebound = km.stamp();
        assert_ne!(first, rebound);
        km.reset(Action::GotoLine).unwrap();
        assert_ne!(rebound, km.stamp());
        let reset = km.stamp();
        km.reset_all();
        assert_ne!(reset, km.stamp());
        assert_ne!(Keymap::defaults().stamp(), Keymap::defaults().stamp());
        // A clone is the same content, so it keeps the stamp.
        assert_eq!(km.clone().stamp(), km.stamp());
    }

    /// Ids are config keys and menu titles are what users see: both unique.
    #[test]
    fn ids_and_menu_titles_are_unique() {
        let mut ids: Vec<_> = Action::ALL.iter().map(|a| a.id()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), Action::ALL.len());
        let mut titles: Vec<_> = Action::ALL.iter().map(|a| a.menu().title).collect();
        titles.sort_unstable();
        titles.dedup();
        assert_eq!(titles.len(), Action::ALL.len());
        for action in Action::ALL {
            assert_eq!(Action::from_id(action.id()), Some(action));
            assert!(!action.menu().title.is_empty());
        }
    }

    /// The shortcut list names each command as the menus and the command
    /// bar do — its menu title, less the "…" — in every language. It said
    /// "Toggle split view" where the menu said "Split View", "Project call
    /// graph" for "Call Graph", "Talk (voice)" for "Talk", and in French,
    /// Chinese, Japanese and Korean another name for Jump to a Control.
    /// One stays its own: the list's "Find in File", where the Edit menu
    /// has the platform's "Find…" (and voice says "find" to it). In a list
    /// with no menu round it, a bare "Find" would not say what is searched;
    /// and "Find" is already the agent's name for a semantic search.
    #[test]
    fn the_shortcut_list_names_each_command_as_the_menu_does() {
        for lang in crate::i18n::Lang::ALL {
            crate::i18n::with_lang(lang, || {
                for action in Action::ALL {
                    if action == Action::FindInFile {
                        continue;
                    }
                    let title = crate::i18n::lookup(action.menu().title);
                    assert_eq!(
                        action.label().to_lowercase(),
                        title.trim_end_matches('…').to_lowercase(),
                        "{lang:?}: {action:?}"
                    );
                }
            });
        }
    }
}
