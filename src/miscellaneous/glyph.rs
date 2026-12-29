//! Custom line icons for the chrome (toolbar, menus, nav, panel toggles), drawn
//! as authored SVG so they carry smooth curves and a consistent thin, rounded
//! stroke — one family, native to clew, in place of a third-party icon font.
//!
//! Each icon is original geometry on a 24-unit grid, `fill:none`, stroke width 2,
//! round caps and joins. The stroke color is injected per call (FG / DIM / …),
//! and the SVG is rendered by iced's `svg` widget (the same resvg backend used
//! for math/mermaid).

use iced::widget::svg;
use iced::{Color, Element};

/// Which icon to draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    // Toolbar
    /// An open book: a page read as rendered.
    OpenBook,
    /// A page laid out in panels: the project's overview.
    Layout,
    Stats,
    Ask,
    Debug,
    CallGraph,
    ImportGraph,
    /// The type map: a base type over two derived ones.
    TypeMap,
    /// The project's maps: a table linked to two others.
    ProjectMaps,
    TextLines,
    Plug,
    Help,
    Settings,
    // More menu
    Note,
    Info,
    /// Lines of code, two set in, with the guide line their indent draws
    /// (the View menu's Indent guides).
    IndentGuides,
    /// The arrow of the pointer: what is shown where it rests (the View
    /// menu's Info when the pointer rests).
    Pointer,
    /// A commit on its line: which one last changed the line the caret is
    /// on (the View menu's Inline Blame).
    Blame,
    Lightbulb,
    /// A capital sigma: Lean's terms drawn as mathematics (Math Notation).
    MathNotation,
    Minimap,
    Sparkle,
    /// Play, and a spark: a run the AI works out (Fake Run).
    FakeRun,
    /// A warning triangle: the project's weak spots.
    WeakSpots,
    /// A box over two, joined: how the project is put together.
    Architecture,
    /// A signpost, a board pointing each way: the roadmap.
    Roadmap,
    /// A step over, and a spark: a run the AI works out, stepped through
    /// (Fake Debug).
    FakeDebug,
    /// A speech bubble, and a spark: a question the AI answers (Ask).
    AskAi,
    Compass,
    Skim,
    Folder,
    /// A folder, open: one to open.
    FolderOpen,
    Diff,
    TimeTravel,
    Remote,
    Shortcuts,
    // Chrome: nav + panel toggles
    ArrowLeft,
    ArrowRight,
    /// Back along the trail.
    ChevronLeft,
    PanelLeft,
    PanelRight,
    /// The panel under the code: runs and the debugger.
    PanelBottom,
    // The systems code is built for: the status bar's platform picker
    /// An apple, bitten: macOS and iOS.
    Apple,
    /// A penguin: Linux.
    Penguin,
    /// Four panes: Windows.
    Panes,
    /// A robot's head under its two antennae: Android.
    Android,
    /// A screen on its stand: a system with no mark of its own.
    Machine,
    // Small UI actions / indicators
    Edit,
    Close,
    ChevronDown,
    ChevronUp,
    CheckCircle,
    Circle,
    Search,
    /// A list ticked off: the Progress view.
    ListChecks,
    /// A git tag on a commit.
    Tag,
    // What a plugin's view or tool may wear (`ui::plugin_icon`): none of
    // them the mark of a feature of Clew's own, nor drawn like one.
    /// A cylinder in two bands: a database.
    Database,
    /// A cloud: a service somewhere else.
    Cloud,
    /// Two racks, a light on each: a server.
    Server,
    /// A bolt of lightning: what is run, or fires.
    Bolt,
    /// A key: what is kept secret, or lets one in.
    Key,
    /// A shield: what is guarded.
    Shield,
    /// A bell: what one is told of.
    Bell,
    /// A pie, a slice of it set apart: figures.
    PieChart,
    /// Two people: who uses it.
    Users,
    /// One person: theirs.
    User,
    /// The globe: anyone anywhere.
    Globe,
    /// A mark in an octagon: something is wrong there.
    Alert,
    /// A cross in a circle: the Problems view, what the language servers
    /// say is wrong, and an error among it. (Not a mark in a triangle:
    /// that is [`Glyph::WeakSpots`], what the AI thinks may be wrong.)
    CircleX,
    /// A funnel: the ones let through.
    Filter,
    /// A question mark, bare: not known.
    Question,
    /// The brackets and the slash of a tag: code.
    Code,
    /// A grid under its head: a table of a database.
    Table,
    /// A pail: where files are kept.
    Bucket,
    /// An f, as mathematics writes one: a function.
    Function,
    /// A star: what one keeps an eye on; filled for what one does.
    Star,
    StarFilled,
    /// Two candles with their wicks: prices.
    Candles,
    /// A month's page: what is to come.
    Calendar,
    /// A paper, with a picture on its front.
    News,
    /// Two coins, one over the other: money put together.
    Coins,
    /// A paper with a seal on it: a bond.
    Certificate,
    /// An hourglass: what ends on a day.
    Hourglass,
    /// A front of columns: a bank, a state's money.
    Bank,
    // Graph-map header
    List,
    Cube,
    /// A box with its lid on: files packed in one.
    Archive,
    Pause,
    Play,
    Book,
    /// A prompt: a command to run (a lone chevron read as a submenu).
    Prompt,
    /// A book with an A on its cover: the glossary.
    Dictionary,
    /// A crosshair: put the view back where it starts.
    Recenter,
    // Voice and the Ask window
    Mic,
    /// A speaker, sounding: Clew speaking.
    Speaker,
    /// A filled square: stop.
    Stop,
    Expand,
    Shrink,
    /// Two chevrons down: open every branch of a tree.
    ExpandAll,
    /// Two chevrons up: close them.
    CollapseAll,
    /// Rows, the first of them open: what a data file holds, as a tree.
    Tree,
    /// Lines that branch off a stem: what is in the file being read, the
    /// Outline.
    Outline,
    // What a right-click in a table offers.
    /// A grid with a row of it filled.
    PickRow,
    /// A grid with a column of it filled.
    PickColumn,
    /// A frame, dashed, and all in it filled.
    PickAll,
    /// An arrow up beside lines that grow: the least first.
    SortUp,
    /// An arrow down beside lines that shrink: the most first.
    SortDown,
    /// An arrow down beside lines alike: in no order but the file's.
    Unsorted,
    // The window's chrome
    /// The app menu of Windows and Linux (three bars).
    Menu,
    /// More (three dots).
    More,
    /// Search the text of the files: a lens over the marks code is written
    /// between.
    SearchCode,
    /// Semantic search: a lens inside a frame's four corners.
    FindMeaning,
    /// The reading trail: two stops joined by a winding path.
    Route,
    /// A file as its diagram: a box, and two it leads to.
    Diagram,
    /// Values hidden until they are asked for: a field of dots.
    Hidden,
    /// What a project's tree leaves out, shown or not (the Files view's
    /// switch): a file drawn in dashes — there, and not the project's.
    Ignored,
    /// A value's flow: a path that bends back on itself to an arrow.
    Flow,
    /// What the reader shows (the View menu).
    Eye,
    ChevronRight,
    /// Kept on this computer.
    Lock,
    /// Send what was typed (an arrow up).
    Send,
    Check,
    /// Copy: a sheet over the one it was copied from.
    Copy,
    /// A file: a page with its corner folded.
    File,
    /// A page of text: the file's page, lines on it.
    TextFile,
    /// A picture: a frame, a hill and the sun (an image file).
    Image,
    /// A pair of braces: a symbol, in the command bar.
    Braces,
    /// What leans on a function: one box over the boxes under it.
    Network,
    /// ⊢, the sign a Lean goal is stated after: a proof's goals.
    Turnstile,
    /// A note, and a spark: what the AI wrote of the code (the margin's
    /// explanations).
    Explanations,
    /// When something was: a clock face.
    Clock,
    /// A line of work forking off another: a git branch.
    Branch,
    /// A speech bubble: ask Clew, in the command bar.
    Message,
    // Settings' pages, and Ask's sessions
    Sun,
    Refresh,
    Plus,
    /// Less of something: the code's text a size smaller.
    Minus,
    // The debugger's controls, drawn as the IDEs draw them, so a reader
    // who has stepped through code elsewhere knows them on sight.
    /// A bar and a play: run on to the next stop.
    Continue,
    /// An arc over a line's dot: run the line, calls and all.
    StepOver,
    /// An arrow down to the dot: into the call on the line.
    StepInto,
    /// An arrow up from the dot: out to the caller.
    StepOut,
    /// The step over's arc, turned back: the step before.
    StepBack,
    /// One arrow round, back to its start: run it again from the top.
    Restart,
    /// A waste bin: what a view keeps, emptied.
    Bin,
    /// An arrow turned back: what was just emptied, brought back.
    Undo,
    // What a right-click on code or on a file offers, each row its mark.
    /// An arrow down a line and along the next: go to where it is made.
    GoTo,
    /// A hash: a macro, as C writes its own and Rust its attributes.
    Hash,
    /// A flask: tests.
    Flask,
    /// Fields laid in rows, no two alike: how a type lies in memory.
    MemoryLayout,
    /// A dot, as a breakpoint stands in the gutter.
    Breakpoint,
    /// A ring with an equals sign in it: a breakpoint that stops only if.
    BreakpointIf,
    /// An arrow out of a box: shown outside Clew.
    External,
    /// A frame in two equal halves: the split view. (Not a panel's mark,
    /// whose line is off to its side — that one shows and hides the margin.)
    SplitView,
    /// A window with its title bar: another application's.
    AppWindow,
    /// A window with its title bar and a plus in it: another of Clew's.
    NewWindow,
    /// Two arrows, one each way: the code and the PDF made of it, each where
    /// the other is.
    Sync,
}

impl Glyph {
    /// Whether this is the mark of the AI itself: the spark, and Ask.
    /// Leading a menu's row or standing on the strip, it is drawn in the
    /// accent, and nothing else there is. A command's own glyph that only
    /// spends a call (Explain All's lines, the fake runs) is a tool like
    /// the rest, in the chrome's grey: in the accent, the strip read as a
    /// column of links.
    pub fn marks_ai(self) -> bool {
        matches!(self, Glyph::Sparkle | Glyph::AskAi)
    }
}

/// The window buttons Clew draws on Windows and Linux. Their own family:
/// hairline geometry on a 10-unit grid, the way those systems draw them,
/// not the chrome's rounded strokes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowGlyph {
    Minimize,
    Maximize,
    /// Maximized: two overlapping frames, "make it a window again".
    Restore,
    Close,
}

/// The inner SVG for a glyph — original geometry, 24×24, stroked (a few filled
/// dots set `fill`/`stroke` inline). Single-quoted attributes so the wrapper's
/// double-quoted `stroke` substitution stays clean.
fn body(g: Glyph) -> &'static str {
    use Glyph::*;
    match g {
        OpenBook => {
            "<path d='M2 3h6a4 4 0 0 1 4 4v14a3 3 0 0 0-3-3H2z'/>\
             <path d='M22 3h-6a4 4 0 0 0-4 4v14a3 3 0 0 1 3-3h7z'/>"
        }
        Layout => {
            "<rect x='3' y='3' width='18' height='18' rx='2'/><path d='M3 9h18'/><path d='M9 21V9'/>"
        }
        // Three bars, each a box drawn in the strip's line, no axis: the
        // axis's L read as a box half drawn beside the strip's whole ones;
        // bars as single lines carried half the ink of the glyphs round
        // them, and solid ones a heavier line than any. Boxes weigh what
        // Layout's does, and as far apart as they are wide inside.
        Stats => {
            "<rect x='3' y='12' width='3.8' height='8.5' rx='1'/>\
             <rect x='10.1' y='3.5' width='3.8' height='17' rx='1'/>\
             <rect x='17.2' y='7.5' width='3.8' height='13' rx='1'/>"
        }
        Ask => {
            "<path d='M6.5 5 H17.5 A2.5 2.5 0 0 1 20 7.5 V13.5 A2.5 2.5 0 0 1 17.5 16 H10 L6 19.5 V16 A2.5 2.5 0 0 1 3.5 13.5 V7.5 A2.5 2.5 0 0 1 6.5 5 Z'/>"
        }
        // At 90%, its line kept: its legs reach the grid's edges, and at
        // full size it stood the strip's largest.
        Debug => {
            "<g transform='translate(12 12) scale(0.9) translate(-12 -12)' stroke-width='2.111'>\
             <path d='m8 2 1.88 1.88'/><path d='M14.12 3.88 16 2'/>\
             <path d='M9 7.13v-1a3.003 3.003 0 1 1 6 0v1'/>\
             <path d='M12 20c-3.3 0-6-2.7-6-6v-3a4 4 0 0 1 4-4h4a4 4 0 0 1 4 4v3c0 3.3-2.7 6-6 6'/>\
             <path d='M12 20v-9'/><path d='M6.53 9C4.6 8.8 3 7.1 3 5'/><path d='M6 13H2'/>\
             <path d='M3 21c0-2.1 1.7-3.9 3.8-4'/><path d='M20.97 5c0 2.1-1.6 3.8-3.5 4'/>\
             <path d='M22 13h-4'/><path d='M17.2 17c2.1.1 3.8 1.9 3.8 4'/></g>"
        }
        CallGraph => {
            "<path d='M12 8.65 L7.3 15.25'/><path d='M12 8.65 L16.7 15.25'/>\
             <circle cx='12' cy='7.25' r='2.2'/><circle cx='6.5' cy='16.75' r='2.2'/><circle cx='17.5' cy='16.75' r='2.2'/>"
        }
        // One file bringing in another: two modules, the one joined to the
        // other (an arrow into a tray read as a download). Its modules
        // square and a little larger, the whole 18.5 across: two small
        // boxes on a diagonal, half its square empty, it read a size under
        // the views listed with it.
        ImportGraph => {
            "<rect x='2.75' y='2.75' width='8.25' height='8.25' rx='2'/>\
             <rect x='13' y='13' width='8.25' height='8.25' rx='2'/>\
             <path d='M6.875 11v4.125a2 2 0 0 0 2 2H13'/>"
        }
        TypeMap => {
            "<path d='M8.3 10a.7.7 0 0 1-.626-1.079L11.4 3a.7.7 0 0 1 1.198-.043L16.3 8.9a.7.7 0 0 1-.572 1.1Z'/>\
             <rect x='3' y='14' width='7' height='7' rx='1'/><circle cx='17.5' cy='17.5' r='3.5'/>"
        }
        // Sheets stacked: the project's graphs, one over another — schema,
        // routes, wiring. (A folded map is the Minimap's.)
        ProjectMaps => {
            "<path d='M12 3.5 L20.5 7.75 L12 12 L3.5 7.75 Z'/>\
             <path d='M3.5 12 L12 16.25 L20.5 12'/><path d='M3.5 16.25 L12 20.5 L20.5 16.25'/>"
        }
        // Lines of text and a spark: what clew writes of the code (lines
        // alone read as "align left").
        TextLines => {
            "<path d='M3 6h8'/><path d='M3 12h18'/><path d='M3 18h14'/>\
             <path d='M18 2.5C18.4 5 19 5.6 21.5 6C19 6.4 18.4 7 18 9.5C17.6 7 17 6.4 14.5 6C17 5.6 17.6 5 18 2.5Z' fill='STROKE' stroke-width='1.2'/>"
        }
        // A plug: what a language server is to clew.
        Plug => {
            "<path d='M12 22v-5'/><path d='M9 8V2'/><path d='M15 8V2'/>\
             <path d='M18 8v5a4 4 0 0 1-4 4h-4a4 4 0 0 1-4-4V8Z'/>"
        }
        // A question in a circle: help, the tutorial.
        // At 90%, its line kept: the strip's circles are 20 across, and
        // at the grid's full 22 it stood larger than the check above it.
        Help => {
            "<g transform='translate(12 12) scale(0.9) translate(-12 -12)' stroke-width='2.111'>\
             <circle cx='12' cy='12' r='10'/><path d='M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3'/>\
             <path d='M12 17h.01'/></g>"
        }
        // At 95%, its line kept: the grid's full 20 high, it stood two
        // units over every tool above it on the strip.
        Settings => {
            "<g transform='translate(12 12) scale(0.95) translate(-12 -12)' stroke-width='2'>\
             <path d='M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z'/>\
             <circle cx='12' cy='12' r='3'/></g>"
        }
        // A sheet 15.2 by 18, as the Book is: 14 by 17, it stood a size
        // under the views beside it on the sidebar's strip; 16 by 19, a
        // closed shape full of lines, it read the largest of them — a
        // shape that fills its box reads larger than a drawing of parts as
        // wide.
        Note => {
            "<rect x='4.4' y='2.975' width='15.2' height='18.05' rx='1.9'/>\
             <path d='M8.2 7.725 H15.8'/><path d='M8.2 12 H15.8'/><path d='M8.2 16.275 H12.95'/>"
        }
        Info => {
            "<circle cx='12' cy='12' r='8'/><path d='M12 11 V15.5'/>\
             <circle cx='12' cy='8.4' r='0.9' fill='STROKE' stroke='none'/>"
        }
        // A line, and under its start the guide beside the two lines set
        // in under it.
        IndentGuides => {
            "<path d='M4 5 H14'/><path d='M4 9.5 V19.5'/>\
             <path d='M9 12 H20'/><path d='M9 19 H16.5'/>"
        }
        // The pointer's arrow, its tail down and right.
        Pointer => "<path d='M6.5 3 V18 L10.1 14.6 L12.8 20.3 L15.3 19.2 L12.6 13.5 H17.5 Z'/>",
        // A commit's ring on its line, 20 across as the rows' marks about
        // it are. (It wore Time Travel's clock, the header's tool two rows
        // up: one mark for two things.)
        Blame => "<circle cx='12' cy='12' r='5'/><path d='M1.5 12 H7'/><path d='M17 12 H22.5'/>",
        Lightbulb => {
            "<path d='M12 4 A5 5 0 0 1 15 13 C14.4 13.8 14 14.4 14 15.5 H10 C10 14.4 9.6 13.8 9 13 A5 5 0 0 1 12 4 Z'/>\
             <path d='M10 18 H14'/><path d='M10.7 20 H13.3'/>"
        }
        // A sum's sign, 14 across and 16 tall as the strip's marks are.
        MathNotation => "<path d='M19 7 V4 H5 L12 12 L5 20 H19 V17'/>",
        Minimap => {
            "<path d='M4 6.5 L9.5 4.5 L14.5 6.5 L20 4.5 V17.5 L14.5 19.5 L9.5 17.5 L4 19.5 Z'/>\
             <path d='M9.5 4.5 V17.5'/><path d='M14.5 6.5 V19.5'/>"
        }
        // Filled, its points full width and its body broad: drawn in
        // outline, the four thin points closed up at 12 px into a dot, read
        // as a list's bullet before "Why is this line here?" — the one sign
        // that a control spends an AI call, not recognised as one; filled
        // thin, it read at 11 px as a narrow diamond.
        Sparkle => {
            "<path d='M12 1.5 C12.9 8.4 15.6 11.1 22.5 12 C15.6 12.9 12.9 15.6 12 22.5 C11.1 15.6 8.4 12.9 1.5 12 C8.4 11.1 11.1 8.4 12 1.5 Z' fill='STROKE' stroke-width='2.2'/>"
        }
        // One box over two, joined down to them: a whole, its parts and
        // what joins them.
        // At 95%, its line kept: 20 across, as Layout above it is.
        Architecture => {
            "<g transform='translate(12 12) scale(0.95) translate(-12 -12)' stroke-width='2'>\
             <rect x='8' y='2.5' width='8' height='6' rx='1.5'/>\
             <rect x='2.5' y='15.5' width='8' height='6' rx='1.5'/>\
             <rect x='13.5' y='15.5' width='8' height='6' rx='1.5'/>\
             <path d='M12 8.5V12M6.5 15.5V12H17.5V15.5'/></g>"
        }
        // A signpost: two boards on a post, one pointing each way — which
        // way to go next. (Two stops joined by a winding line is the
        // reading trail's, `Route`, and a folded map the minimap's: the
        // same mark twice said one feature for two. A road running off
        // ahead read as three loose strokes.) 17 across and 19 high, its
        // boards as far apart as they are open inside.
        Roadmap => {
            "<path d='M4 2.5H17L20.5 5L17 7.5H4Z'/>\
             <path d='M20 11.5H7L3.5 14L7 16.5H20Z'/>\
             <path d='M12 7.5v4M12 16.5v5'/>"
        }
        // A triangle with a mark in it: look here.
        WeakSpots => {
            "<path d='M10.3 4.2 L2.6 17.5 A2 2 0 0 0 4.3 20.5 H19.7 A2 2 0 0 0 21.4 17.5 L13.7 4.2 A2 2 0 0 0 10.3 4.2 Z'/>\
             <path d='M12 9.5 V13.5'/><circle cx='12' cy='16.8' r='0.9' fill='STROKE' stroke='none'/>"
        }
        // Run's own play, where Run draws it, and the spark of what the AI
        // writes in the corner it leaves free: in the strip's column, the
        // play lines up with Run's above it.
        FakeRun => {
            "<path d='M7 3.5 L20 12 L7 20.5 Z'/>\
             <path d='M20 0.6C20.39 3.03 20.97 3.61 23.4 4C20.97 4.39 20.39 4.97 20 7.4C19.61 4.97 19.03 4.39 16.6 4C19.03 3.61 19.61 3.03 20 0.6Z' fill='STROKE' stroke-width='1'/>"
        }
        // Debug's own bug, where Debug draws it and as large, the spark in
        // place of its right antenna and upper leg — as Fake Run is Run's
        // play and the spark: each fake one its real twin, worked out by
        // the AI, lined up with it.
        FakeDebug => {
            "<g transform='translate(12 12) scale(0.9) translate(-12 -12)' stroke-width='2.111'>\
             <path d='m8 2 1.88 1.88'/>\
             <path d='M9 7.13v-1a3.003 3.003 0 1 1 6 0v1'/>\
             <path d='M12 20c-3.3 0-6-2.7-6-6v-3a4 4 0 0 1 4-4h4a4 4 0 0 1 4 4v3c0 3.3-2.7 6-6 6'/>\
             <path d='M12 20v-9'/><path d='M6.53 9C4.6 8.8 3 7.1 3 5'/><path d='M6 13H2'/>\
             <path d='M3 21c0-2.1 1.7-3.9 3.8-4'/>\
             <path d='M22 13h-4'/><path d='M17.2 17c2.1.1 3.8 1.9 3.8 4'/></g>\
             <path d='M20 0.6C20.39 3.03 20.97 3.61 23.4 4C20.97 4.39 20.39 4.97 20 7.4C19.61 4.97 19.03 4.39 16.6 4C19.03 3.61 19.61 3.03 20 0.6Z' fill='STROKE' stroke-width='1'/>"
        }
        // Ask's bubble, and the spark Explain and the fake runs carry: what
        // spends an AI call bears it. The bubble as large as the strip's
        // boxes and centred where they are, its outline left open at the
        // corner the spark stands in, as Explain All's first line stops
        // short of it: drawn smaller to keep the corner whole, the bubble
        // stood a size under the gear below it; and with a whole bubble
        // and the spark centred together, it stood left of that gear.
        AskAi => {
            "<path d='M12 3H5a2 2 0 0 0-2 2v16l4-4h12a2 2 0 0 0 2-2v-3'/>\
             <path d='M18 2.5C18.4 5 19 5.6 21.5 6C19 6.4 18.4 7 18 9.5C17.6 7 17 6.4 14.5 6C17 5.6 17.6 5 18 2.5Z' fill='STROKE' stroke-width='1.2'/>"
        }
        // 19 across: a round glyph a little over the square ones' 18, to
        // look their size. 16 across, it stood small among the views.
        Compass => "<circle cx='12' cy='12' r='9.5'/><path d='M12 5 L14.6 12 L12 19 L9.4 12 Z'/>",
        // Folded together on to a line: the bodies skimmed over, their
        // signatures left. The two arrowheads alone were 10 across, half
        // the width of the tools beside them over a file; drawn wider, they
        // read as the × that closes.
        Skim => "<path d='m7 21 5-5 5 5'/><path d='m7 3 5 5 5-5'/><path d='M3 12h18'/>",
        // At 95%, its line kept, and about the grid's middle: 20 across, a
        // closed shape as wide as the grid allows, it stood the largest of
        // the sidebar's views, and half a unit over their middle. Open, the
        // same: the two take each other's place in the tree.
        Folder => {
            "<g transform='translate(12 12) scale(0.95) translate(-12 -11.5)' stroke-width='2'>\
             <path d='M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z'/></g>"
        }
        FolderOpen => {
            "<g transform='translate(12 12) scale(0.95) translate(-12 -11.5)' stroke-width='2'>\
             <path d='m6 14 1.5-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.54 6a2 2 0 0 1-1.95 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H18a2 2 0 0 1 2 2v2'/></g>"
        }
        // Two versions, compared.
        Diff => {
            "<circle cx='18' cy='18' r='3'/><circle cx='6' cy='6' r='3'/>\
             <path d='M13 6h3a2 2 0 0 1 2 2v7'/><path d='M11 18H8a2 2 0 0 1-2-2V9'/>"
        }
        // A clock turned back.
        TimeTravel => {
            "<path d='M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8'/>\
             <path d='M3 3v5h5'/><path d='M12 7v5l4 2'/>"
        }
        Remote => {
            "<circle cx='12' cy='12' r='8'/><path d='M4 12 H20'/>\
             <path d='M12 4 C8.6 6 8.6 18 12 20 C15.4 18 15.4 6 12 4'/>"
        }
        Shortcuts => {
            "<path d='M10 8h.01'/><path d='M12 12h.01'/><path d='M14 8h.01'/><path d='M16 12h.01'/>\
             <path d='M18 8h.01'/><path d='M6 8h.01'/><path d='M7 16h10'/><path d='M8 12h.01'/>\
             <rect width='20' height='16' x='2' y='4' rx='2'/>"
        }
        ArrowLeft => "<path d='M11 5.5 L4.5 12 L11 18.5'/><path d='M5 12 H19.5'/>",
        ArrowRight => "<path d='M13 5.5 L19.5 12 L13 18.5'/><path d='M19 12 H4.5'/>",
        PanelLeft => "<rect width='18' height='18' x='3' y='3' rx='2'/><path d='M9 3v18'/>",
        PanelRight => "<rect width='18' height='18' x='3' y='3' rx='2'/><path d='M15 3v18'/>",
        PanelBottom => "<rect width='18' height='18' x='3' y='3' rx='2'/><path d='M3 15h18'/>",
        // The systems' marks, each drawn in this family's line so that they
        // sit among the bar's other glyphs: a system is known by its mark
        // before its name is read.
        Apple => {
            "<path d='M12 7.6C10.9 6.7 9.6 6.2 8.3 6.2C5.7 6.2 4 8.4 4 11.3C4 15.3 6.6 21 9.2 21\
             C10.3 21 11 20.3 12 20.3C13 20.3 13.7 21 14.8 21C16.6 21 18.4 18.4 19.4 15.6\
             C17.9 14.9 17 13.5 17 12C17 10.6 17.7 9.4 18.9 8.6C18 7.1 16.8 6.2 15.7 6.2\
             C14.4 6.2 13.1 6.7 12 7.6Z'/>\
             <path d='M12.2 4.4C12.4 3 13.4 2 14.9 1.8'/>"
        }
        // Its two sides, its feet under them, its beak and its eyes: the
        // outline alone read as a pear.
        Penguin => {
            "<path d='M12 2.5C9.8 2.5 8.5 4.2 8.5 6.4C8.5 8.6 7.6 9.9 6.5 11.6C5.4 13.3 4.5 15 4.5 16.8\
             C4.5 18.2 5.2 19.2 6.3 19.8'/>\
             <path d='M12 2.5C14.2 2.5 15.5 4.2 15.5 6.4C15.5 8.6 16.4 9.9 17.5 11.6C18.6 13.3 19.5 15 19.5 16.8\
             C19.5 18.2 18.8 19.2 17.7 19.8'/>\
             <path d='M4.8 21.5H10.4L9.3 19.4'/><path d='M19.2 21.5H13.6L14.7 19.4'/>\
             <path d='M10.4 7.6C10.9 7 11.4 6.8 12 6.8C12.6 6.8 13.1 7 13.6 7.6C13.1 8.5 12.6 8.9 12 8.9\
             C11.4 8.9 10.9 8.5 10.4 7.6Z' fill='STROKE' stroke-width='0.6'/>\
             <circle cx='10.6' cy='5.2' r='0.55' fill='STROKE' stroke='none'/>\
             <circle cx='13.4' cy='5.2' r='0.55' fill='STROKE' stroke='none'/>"
        }
        // Filled, as the mark is: four panes in outline read as a grid of
        // apps, and a frame with a cross as a table.
        Panes => {
            "<rect x='3.5' y='3.5' width='7.5' height='7.5' rx='0.8' fill='STROKE' stroke='none'/>\
             <rect x='13' y='3.5' width='7.5' height='7.5' rx='0.8' fill='STROKE' stroke='none'/>\
             <rect x='3.5' y='13' width='7.5' height='7.5' rx='0.8' fill='STROKE' stroke='none'/>\
             <rect x='13' y='13' width='7.5' height='7.5' rx='0.8' fill='STROKE' stroke='none'/>"
        }
        Android => {
            "<path d='M2.5 19a9.5 9.5 0 0 1 19 0z'/>\
             <path d='M6.4 5l2.5 4.4'/><path d='M17.6 5l-2.5 4.4'/>\
             <circle cx='8' cy='14.6' r='1.1' fill='STROKE' stroke='none'/>\
             <circle cx='16' cy='14.6' r='1.1' fill='STROKE' stroke='none'/>"
        }
        Machine => {
            "<rect x='3' y='4' width='18' height='12' rx='2'/><path d='M8 20h8'/><path d='M12 16v4'/>"
        }
        Edit => "<path d='M15.5 5 L19 8.5 L8.5 19 L4.5 20 L5.5 16 Z'/><path d='M13.5 7 L17 10.5'/>",
        Close => "<path d='M6 6 L18 18'/><path d='M18 6 L6 18'/>",
        ChevronDown => "<path d='m6 9 6 6 6-6'/>",
        ChevronUp => "<path d='m18 15-6-6-6 6'/>",
        // 20 across, as the strip's other circles: at 18 it stood smaller
        // than Help under it.
        CheckCircle => "<circle cx='12' cy='12' r='9'/><path d='M7.9 12 L11.1 15.2 L16.3 9.2'/>",
        Circle => "<circle cx='12' cy='12' r='8'/>",
        // The design's own magnifier.
        Search => "<circle cx='11' cy='11' r='8'/><path d='m21 21-4.3-4.3'/>",
        // 16 high, as the text search is: its lines 7 apart (6, it was 14
        // high, short of the views it takes its place among).
        ListChecks => {
            "<path d='m3 6 2 2 4-4'/><path d='m3 18 2 2 4-4'/>\
             <path d='M13 5 H21'/><path d='M13 12 H21'/><path d='M13 19 H21'/>"
        }
        Tag => {
            "<path d='M12.6 2.6A2 2 0 0 0 11.2 2H4a2 2 0 0 0-2 2v7.2a2 2 0 0 0 .6 1.4l8.7 8.7a2.4 2.4 0 0 0 3.4 0l6.6-6.6a2.4 2.4 0 0 0 0-3.4z'/>\
             <circle cx='7.5' cy='7.5' r='1.2' fill='STROKE' stroke='none'/>"
        }
        // Lucide's list, edge to edge of the grid as [`ListChecks`] beside
        // it is, its lines where that one's are: drawn 14 across and 10
        // down it stood a fifth smaller than every icon in the View menu's
        // column.
        List => {
            "<path d='M3 5h.01'/><path d='M8 5h13'/>\
             <path d='M3 12h.01'/><path d='M8 12h13'/>\
             <path d='M3 19h.01'/><path d='M8 19h13'/>"
        }
        Cube => {
            "<path d='M12 3.8 L19.5 8 V16 L12 20.2 L4.5 16 V8 Z'/>\
             <path d='M4.5 8 L12 12.2 L19.5 8'/><path d='M12 12.2 V20.2'/>"
        }
        // As tall as the strip's other glyphs (17 of 24, the graphs' and
        // the bug's): at 13 tall, Run and Fake Run read a size smaller
        // than the tools above and below them. The play's point set right
        // of the middle, so its weight is where the eye centres it.
        Pause => {
            "<rect x='6.75' y='3.5' width='3.5' height='17' rx='1'/>\
             <rect x='13.75' y='3.5' width='3.5' height='17' rx='1'/>"
        }
        Play => "<path d='M7 3.5 L20 12 L7 20.5 Z'/>",
        Continue => "<path d='M5.5 4 V20'/><path d='M9.5 4 L20.5 12 L9.5 20 Z'/>",
        StepOver => {
            "<path d='M4.5 13.5 A7 7 0 0 1 18.5 13.5'/><path d='M15.5 10.5 L18.5 13.5 L21.5 10.5'/>\
             <circle cx='11.5' cy='19' r='2' fill='STROKE' stroke='none'/>"
        }
        StepInto => {
            "<path d='M12 3.5 V13.5'/><path d='M8 9.5 L12 13.5 L16 9.5'/>\
             <circle cx='12' cy='19' r='2' fill='STROKE' stroke='none'/>"
        }
        StepOut => {
            "<path d='M12 14 V4'/><path d='M8 8 L12 4 L16 8'/>\
             <circle cx='12' cy='19' r='2' fill='STROKE' stroke='none'/>"
        }
        StepBack => {
            "<path d='M19.5 13.5 A7 7 0 0 0 5.5 13.5'/><path d='M2.5 10.5 L5.5 13.5 L8.5 10.5'/>\
             <circle cx='12.5' cy='19' r='2' fill='STROKE' stroke='none'/>"
        }
        // Refresh's first arrow alone: once round, back to the start. At
        // four fifths of the grid's 18, its line as heavy as the others':
        // a whole circle drawn 18 across stood half again as large as the
        // Stop it takes the place of (12) and the steps beside it (14).
        Restart => {
            "<g transform='translate(12 12) scale(0.8) translate(-12 -12)' stroke-width='2.375'>\
             <path d='M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8'/><path d='M3 3v5h5'/></g>"
        }
        // 18 high and 15.2 wide, as the Note: at 19 by 16, a closed shape,
        // it read the largest of the views listed with it, drawings of
        // parts no wider than it was tall.
        Book => {
            "<path d='M4.4 18.65V5.35A2.375 2.375 0 0 1 6.775 2.975H19.6v18.05H6.775\
             a2.375 2.375 0 0 1 0-4.75H19.6'/>"
        }
        Prompt => "<path d='m5 7 5 5-5 5'/><path d='M12.5 17H19'/>",
        // The book with an A on its cover, 18 high as the strip's tools
        // round it are, and Book's own 16 wide. The grid's full 20 high,
        // and dense with its letter, it stood larger than they; all of it
        // at 85%, a book under 14 wide, smaller than the page, the bars
        // and the triangle over it.
        Dictionary => {
            "<path d='M4 18.75V5.25A2.25 2.25 0 0 1 6.25 3H20V21H6.25a2.25 2.25 0 0 1 0-4.5H20'/>\
             <path d='M9.9 13l2.6-6.6 2.6 6.6'/><path d='M10.85 10.6h3.3'/>"
        }
        Recenter => {
            "<circle cx='12' cy='12' r='7'/><path d='M12 2v4'/><path d='M12 18v4'/>\
             <path d='M2 12h4'/><path d='M18 12h4'/>"
        }
        // A microphone on its stand.
        Mic => {
            "<rect x='9' y='3' width='6' height='11.5' rx='3'/>\
             <path d='M5.5 11 A6.5 6.5 0 0 0 18.5 11'/><path d='M12 17.5 V21 M8.5 21 H15.5'/>"
        }
        // A speaker, and the sound it makes.
        Speaker => {
            "<path d='M11 5.5 L6.5 9.5 H3.5 V14.5 H6.5 L11 18.5 Z'/>\
             <path d='M15.2 9 A4 4 0 0 1 15.2 15'/><path d='M18 6.2 A8 8 0 0 1 18 17.8'/>"
        }
        // A filled square, its corners rounded: stop.
        Stop => "<rect x='6' y='6' width='12' height='12' rx='2.5' fill='STROKE' stroke='none'/>",
        // Two corners pulled outward: make larger.
        Expand => {
            "<path d='M14 4 H20 V10'/><path d='M20 4 L13.5 10.5'/>\
             <path d='M10 20 H4 V14'/><path d='M4 20 L10.5 13.5'/>"
        }
        // Two chevrons, one under the other: open every branch.
        ExpandAll => "<path d='m7 6 5 5 5-5'/><path d='m7 13 5 5 5-5'/>",
        CollapseAll => "<path d='m7 11 5-5 5 5'/><path d='m7 18 5-5 5 5'/>",
        Tree => {
            "<path d='m3 2.75 3.25 3.25L3 9.25'/><path d='M11 6H21'/>\
             <path d='M14 12.5h7'/><path d='M14 19h7'/>"
        }
        Outline => {
            "<path d='M8.5 5H21'/><path d='M13 12h8'/><path d='M13 19h8'/>\
             <path d='M3.5 5v12a2 2 0 0 0 2 2H8.5'/><path d='M3.5 10a2 2 0 0 0 2 2H8.5'/>"
        }
        PickRow => {
            "<rect x='3.5' y='4.25' width='17' height='15.5' rx='2'/>\
             <rect x='3.5' y='9.5' width='17' height='5' fill='STROKE' stroke='none'/>"
        }
        PickColumn => {
            "<rect x='3.5' y='4.25' width='17' height='15.5' rx='2'/>\
             <rect x='9.5' y='4.25' width='5' height='15.5' fill='STROKE' stroke='none'/>"
        }
        PickAll => {
            "<rect x='3.5' y='4.25' width='17' height='15.5' rx='2' stroke-dasharray='3 3.1'/>\
             <rect x='7.75' y='8.5' width='8.5' height='7' rx='1' fill='STROKE' stroke='none'/>"
        }
        SortUp => {
            "<path d='m3 8 4-4 4 4'/><path d='M7 4v16'/><path d='M13 11h3'/>\
             <path d='M13 15.5h5.5'/><path d='M13 20h8'/>"
        }
        SortDown => {
            "<path d='m3 16 4 4 4-4'/><path d='M7 20V4'/><path d='M13 4h8'/>\
             <path d='M13 8.5h5.5'/><path d='M13 13h3'/>"
        }
        Unsorted => {
            "<path d='m3 16 4 4 4-4'/><path d='M7 20V4'/><path d='M14 6h7'/>\
             <path d='M14 12h7'/><path d='M14 18h7'/>"
        }
        // Two corners pushed inward: make smaller.
        Shrink => {
            "<path d='M20 10 H14 V4'/><path d='M14 10 L20.5 3.5'/>\
             <path d='M4 14 H10 V20'/><path d='M10 14 L3.5 20.5'/>"
        }
        Menu => "<path d='M4.5 7 H19.5'/><path d='M4.5 12 H19.5'/><path d='M4.5 17 H19.5'/>",
        More => {
            "<circle cx='12' cy='12' r='1'/><circle cx='19' cy='12' r='1'/>\
             <circle cx='5' cy='12' r='1'/>"
        }
        // A lens over the marks code is written between: the project's
        // code, searched. Square and whole, as the views beside it on the
        // sidebar's strip are — and not the bare lens, which heads the
        // search field of every view under that strip. Lines of text beside
        // a small lens were 13 high among views of 18; spread to fill the
        // height, or with the lens grown over them, they came apart.
        SearchCode => {
            "<circle cx='11' cy='11' r='8'/><path d='m21 21-4.3-4.3'/>\
             <path d='M9 8.5 7 11l2 2.5'/><path d='m13 13.5 2-2.5-2-2.5'/>"
        }
        FindMeaning => {
            "<path d='M3 7V5a2 2 0 0 1 2-2h2'/><path d='M17 3h2a2 2 0 0 1 2 2v2'/>\
             <path d='M21 17v2a2 2 0 0 1-2 2h-2'/><path d='M7 21H5a2 2 0 0 1-2-2v-2'/>\
             <circle cx='12' cy='12' r='3'/><path d='m16 16-1.9-1.9'/>"
        }
        // 19 high, as the other tall views are (20, it stood over them).
        Route => {
            "<circle cx='6' cy='18.5' r='3'/><circle cx='18' cy='5.5' r='3'/>\
             <path d='M9 18.5h8.5a3.25 3.25 0 0 0 0-6.5h-11a3.25 3.25 0 0 1 0-6.5H15'/>"
        }
        // 18.5 square about the grid's middle: 15 across and two and a
        // half under the middle, it stood small and low beside the other
        // views; at 17, one thin line, still a size under them.
        Flow => {
            "<path d='M2.75 2.75 H14.72 A3.809 3.809 0 0 1 14.72 10.368 H9.28 \
             A3.809 3.809 0 0 0 9.28 17.985 H21.25'/>\
             <path d='M17.985 14.72 L21.25 17.985 L17.985 21.25'/>"
        }
        Eye => {
            "<path d='M2.8 12 C5 7.6 8.2 5.5 12 5.5 C15.8 5.5 19 7.6 21.2 12 C19 16.4 15.8 18.5 12 18.5 C8.2 18.5 5 16.4 2.8 12 Z'/>\
             <circle cx='12' cy='12' r='2.8'/>"
        }
        ChevronRight => "<path d='m9 18 6-6-6-6'/>",
        ChevronLeft => "<path d='m15 18-6-6 6-6'/>",
        Lock => {
            "<rect x='5' y='10.5' width='14' height='9.5' rx='2'/>\
             <path d='M8.5 10.5 V8 A3.5 3.5 0 0 1 15.5 8 V10.5'/>"
        }
        // One stroke, head and stem: a stem drawn on its own, a line with
        // no width to its bounds, was lost at some positions and the arrow
        // read as "^".
        Send => "<path d='M6 11 L12 5 L18 11 M12 5 V19.5'/>",
        Check => "<path d='M5 12.5 L10 17.5 L19.5 7'/>",
        Copy => {
            "<rect x='8' y='8' width='13' height='13' rx='2'/>\
             <path d='M16 8V5a2 2 0 0 0-2-2H5a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h3'/>"
        }
        File => {
            "<path d='M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z'/>\
             <path d='M14 2v4a2 2 0 0 0 2 2h4'/>"
        }
        TextFile => {
            "<path d='M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z'/>\
             <path d='M14 2v4a2 2 0 0 0 2 2h4'/>\
             <path d='M8 13h8'/><path d='M8 17h8'/><path d='M8 9h2'/>"
        }
        Image => {
            "<rect x='3' y='4' width='18' height='16' rx='2.5'/>\
             <circle cx='8.75' cy='9.25' r='1.75'/>\
             <path d='M3.5 17.5 L9.5 12 L14 16 L16.5 13.75 L20.5 17.5'/>"
        }
        Braces => {
            "<path d='M8 3H7a2 2 0 0 0-2 2v5a2 2 0 0 1-2 2 2 2 0 0 1 2 2v5c0 1.1.9 2 2 2h1'/>\
             <path d='M16 21h1a2 2 0 0 0 2-2v-5c0-1.1.9-2 2-2a2 2 0 0 1-2-2V5a2 2 0 0 0-2-2h-1'/>"
        }
        Message => "<path d='M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z'/>",
        Sun => {
            "<circle cx='12' cy='12' r='4'/><path d='M12 2v2'/><path d='M12 20v2'/>\
             <path d='m4.93 4.93 1.41 1.41'/><path d='m17.66 17.66 1.41 1.41'/><path d='M2 12h2'/>\
             <path d='M20 12h2'/><path d='m6.34 17.66-1.41 1.41'/><path d='m19.07 4.93-1.41 1.41'/>"
        }
        Refresh => {
            "<path d='M21 12a9 9 0 0 0-9-9 9.75 9.75 0 0 0-6.74 2.74L3 8'/><path d='M3 3v5h5'/>\
             <path d='M3 12a9 9 0 0 0 9 9 9.75 9.75 0 0 0 6.74-2.74L21 16'/><path d='M16 16h5v5'/>"
        }
        Plus => "<path d='M5 12h14'/><path d='M12 5v14'/>",
        Minus => "<path d='M5 12h14'/>",
        // At 90%, its line kept: from edge to edge of the grid it stood
        // larger than the strip's boxes round it.
        // 18.5 across and 17 high, as the table beside it is.
        Diagram => {
            "<rect x='2.75' y='8.5' width='7' height='7' rx='1.75'/>\
             <rect x='14.75' y='3.5' width='6.5' height='6.5' rx='1.75'/>\
             <rect x='14.75' y='14' width='6.5' height='6.5' rx='1.75'/>\
             <path d='M9.75 12H12.25'/>\
             <path d='M14.75 6.75H13.75a1.5 1.5 0 0 0-1.5 1.5V15.75a1.5 1.5 0 0 0 1.5 1.5H14.75'/>"
        }
        // Lucide's file, its outline in dashes as Lucide's dashed square
        // is: the corners and the fold whole, and between them dashes two
        // units long and some three apart — one unit long, as the square
        // has them, they were dots at a row icon's size.
        Ignored => {
            "<path d='M6 2a2 2 0 0 0-2 2'/><path d='M15 2l5 5'/>\
             <path d='M20 20a2 2 0 0 1-2 2'/><path d='M6 22a2 2 0 0 1-2-2'/>\
             <path d='M9.25 2h2.5'/><path d='M20 10v2'/><path d='M20 15v2'/>\
             <path d='M8.7 22h2'/><path d='M13.3 22h2'/>\
             <path d='M4 7.7v2.4'/><path d='M4 13.9v2.4'/>"
        }
        Hidden => {
            "<rect x='2.5' y='6' width='19' height='12' rx='2.5'/>\
             <circle cx='7.5' cy='12' r='1.35' fill='STROKE' stroke='none'/>\
             <circle cx='12' cy='12' r='1.35' fill='STROKE' stroke='none'/>\
             <circle cx='16.5' cy='12' r='1.35' fill='STROKE' stroke='none'/>"
        }
        Network => {
            "<g transform='translate(12 12) scale(0.9) translate(-12 -12)' stroke-width='2.111'>\
             <rect x='16' y='16' width='6' height='6' rx='1'/><rect x='2' y='16' width='6' height='6' rx='1'/>\
             <rect x='9' y='2' width='6' height='6' rx='1'/>\
             <path d='M5 16v-3a1 1 0 0 1 1-1h12a1 1 0 0 1 1 1v3'/><path d='M12 12V8'/></g>"
        }
        Clock => "<circle cx='12' cy='12' r='10'/><path d='M12 6v6l4 2'/>",
        // As tall as the glyphs beside it, and a little right of the
        // middle: its bar carries its weight, so centred by its box it
        // leaned left.
        Turnstile => "<path d='M7.5 4 V20'/><path d='M7.5 12 H19.5'/>",
        // A page, and clear of its corner the spark Fake Run and Ask carry:
        // the two weighed together sit in the middle, as the glyphs beside
        // them do.
        // What was written about the code: a speech bubble with its lines.
        // No sparkle — that marks what spends an AI call, and showing what
        // was written spends none.
        Explanations => {
            "<path d='M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z'/>\
             <path d='M7.5 8.5 H16.5'/><path d='M7.5 12 H13'/>"
        }
        // Its commits 6 across, as the Trail's stops are, and the whole
        // 18.5 wide: at 5 across and 17 wide, it read thinner than the
        // views listed with it.
        Branch => {
            "<circle cx='5.75' cy='5.5' r='3'/><circle cx='5.75' cy='18.5' r='3'/>\
             <circle cx='18.25' cy='7.5' r='3'/>\
             <path d='M5.75 8.5v7'/><path d='M18.25 10.5c0 4.2-4 5.4-9.6 7.1'/>"
        }
        // A lid and its handle over a bin narrower at its foot, two ribs
        // down it.
        Bin => {
            "<path d='M4 7h16'/><path d='M9.5 7V5.5A1.5 1.5 0 0 1 11 4h2a1.5 1.5 0 0 1 1.5 1.5V7'/>\
             <path d='M6 7l.9 11.6a2 2 0 0 0 2 1.9h6.2a2 2 0 0 0 2-1.9L18 7'/>\
             <path d='M10.25 11v5.5'/><path d='M13.75 11v5.5'/>"
        }
        // An arrowhead at the left, its shaft out to the right, round and
        // back under itself.
        Undo => "<path d='M8.5 5 4 9.5 8.5 14'/><path d='M4 9.5h9.5a5.25 5.25 0 0 1 0 10.5H10'/>",
        // Down the margin, round, and along to an arrowhead.
        GoTo => "<path d='M5 4.5v6.5a4 4 0 0 0 4 4h10.5'/><path d='m15.5 10.5 4.5 4.5-4.5 4.5'/>",
        // Its uprights lean as a written hash's do.
        Hash => {
            "<path d='M9.6 4 8 20'/><path d='M16 4l-1.6 16'/>\
             <path d='M4.6 9h15.4'/><path d='M4 15h15.4'/>"
        }
        // The plugins' icons, each within 19 of the grid as the strip's
        // own are, drawn in its line.
        Archive => {
            "<rect x='2.75' y='4' width='18.5' height='4.75' rx='1.25'/>\
             <path d='M4.5 8.75V18a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2V8.75'/><path d='M10 12.75h4'/>"
        }
        Database => {
            "<ellipse cx='12' cy='6' rx='7.5' ry='3'/>\
             <path d='M4.5 6v12c0 1.66 3.36 3 7.5 3s7.5-1.34 7.5-3V6'/>\
             <path d='M4.5 12c0 1.66 3.36 3 7.5 3s7.5-1.34 7.5-3'/>"
        }
        Cloud => {
            "<path d='M7.2 18.35a4.5 4.5 0 0 1-.6-8.96A6 6 0 0 1 18.1 10.89 3.75 3.75 0 0 1 17.45 18.35Z'/>"
        }
        Server => {
            "<rect x='3' y='3.5' width='18' height='7' rx='2'/>\
             <rect x='3' y='13.5' width='18' height='7' rx='2'/>\
             <path d='M7 7h.01'/><path d='M7 17h.01'/>"
        }
        Bolt => "<path d='M13.5 2.5 4.5 13.5h7l-1 8 9-11h-7z'/>",
        Key => {
            "<circle cx='8' cy='16' r='4.5'/><path d='M11.2 12.8 20.5 3.5'/>\
             <path d='M16.5 7.5l3 3'/><path d='M13.5 10.5l2 2'/>"
        }
        Shield => {
            "<path d='M12 2.8 19.5 5.5v6c0 4.6-3 7.9-7.5 9.7C7.5 19.4 4.5 16.1 4.5 11.5v-6Z'/>"
        }
        Bell => {
            "<path d='M6 15.5v-6a6 6 0 0 1 12 0v6l1.75 2H4.25Z'/>\
             <path d='M10 20.2a2.2 2.2 0 0 0 4 0'/>"
        }
        PieChart => {
            "<path d='M11 4.5A8.5 8.5 0 1 0 19.5 13H11Z'/>\
             <path d='M14.5 2.75a6.75 6.75 0 0 1 6.75 6.75H14.5Z'/>"
        }
        Users => {
            "<circle cx='9' cy='8' r='3.5'/><path d='M2.5 20v-1a5 5 0 0 1 5-5h3a5 5 0 0 1 5 5v1'/>\
             <path d='M16 4.7a3.5 3.5 0 0 1 0 6.6'/><path d='M18.5 14.3a5 5 0 0 1 3 4.7v1'/>"
        }
        User => {
            "<circle cx='12' cy='8' r='3.75'/><path d='M5 20.25v-1a5.25 5.25 0 0 1 5.25-5.25h3.5A5.25 5.25 0 0 1 19 19.25v1'/>"
        }
        Globe => {
            "<circle cx='12' cy='12' r='8.75'/><path d='M3.25 12h17.5'/>\
             <path d='M12 3.25c2.4 2.4 3.6 5.3 3.6 8.75s-1.2 6.35-3.6 8.75c-2.4-2.4-3.6-5.3-3.6-8.75S9.6 5.65 12 3.25Z'/>"
        }
        Alert => {
            "<path d='M8.35 3.25h7.3l5.1 5.1v7.3l-5.1 5.1h-7.3l-5.1-5.1v-7.3Z'/>\
             <path d='M12 7.9v4.9'/><path d='M12 16h.01'/>"
        }
        CircleX => "<circle cx='12' cy='12' r='9'/><path d='m15 9-6 6'/><path d='m9 9 6 6'/>",
        Filter => "<path d='M4 5h16l-6.25 7.5v6.75l-3.5-2V12.5Z'/>",
        Question => {
            "<path d='M8.75 8.75a3.25 3.25 0 1 1 4.9 2.8c-1.05.6-1.65 1.2-1.65 2.45'/><path d='M12 17.75h.01'/>"
        }
        Code => {
            "<path d='M8 7.25 3.25 12 8 16.75'/><path d='M16 7.25 20.75 12 16 16.75'/>\
             <path d='M13.75 5.25l-3.5 13.5'/>"
        }
        Table => {
            "<rect x='3.5' y='4.25' width='17' height='15.5' rx='2'/><path d='M3.5 9.25h17'/>\
             <path d='M3.5 14.5h17'/><path d='M9.75 9.25v10.5'/>"
        }
        Bucket => {
            "<ellipse cx='12' cy='6.75' rx='7.75' ry='2.75'/>\
             <path d='M4.25 6.75 6.2 18.3c.2 1.2 2.7 2.2 5.8 2.2s5.6-1 5.8-2.2L19.75 6.75'/>"
        }
        Function => {
            "<path d='M17.25 4.6c-3-1.1-4.7.3-5.25 3.4l-1.75 8.6c-.6 3-2.1 4-4.75 3'/>\
             <path d='M7.75 10.5h8'/>"
        }
        Star => {
            "<path d='M12 2.95 14.56 9.03 21.13 9.58 16.14 13.89 17.64 20.32 12 16.9 6.36 20.32 7.86 13.89 2.87 9.58 9.44 9.03Z'/>"
        }
        StarFilled => {
            "<path d='M12 2.95 14.56 9.03 21.13 9.58 16.14 13.89 17.64 20.32 12 16.9 6.36 20.32 7.86 13.89 2.87 9.58 9.44 9.03Z' fill='STROKE'/>"
        }
        Candles => {
            "<rect x='4.75' y='6.75' width='5.25' height='8.25' rx='1.1'/>\
             <path d='M7.375 3v3.75'/><path d='M7.375 15v3'/>\
             <rect x='14' y='9' width='5.25' height='8.25' rx='1.1'/>\
             <path d='M16.625 6v3'/><path d='M16.625 17.25V21'/>"
        }
        Calendar => {
            "<rect x='3.5' y='4.75' width='17' height='15.75' rx='2'/><path d='M3.5 9.75h17'/>\
             <path d='M8 2.75v4'/><path d='M16 2.75v4'/>"
        }
        News => {
            "<rect x='3' y='4' width='18' height='16' rx='2'/>\
             <rect x='6.75' y='8' width='4.5' height='4.25' rx='.6'/>\
             <path d='M14.5 8.25h2.75'/><path d='M14.5 12h2.75'/><path d='M6.75 16h10.5'/>"
        }
        // The one behind ends short of the one before it.
        Coins => {
            "<circle cx='9' cy='9' r='6'/>\
             <path d='M16.45 9.18A6 6 0 1 1 9.18 16.45'/>"
        }
        Certificate => {
            "<path d='M11.25 16.5H5a2 2 0 0 1-2-2V5.75a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2V9.5'/>\
             <path d='M7 8.25h7'/><path d='M7 12.25h3.25'/><circle cx='17' cy='14.25' r='2.9'/>\
             <path d='M15.25 16.75v4.25L17 19.9l1.75 1.1v-4.25'/>"
        }
        Hourglass => {
            "<path d='M5.75 3h12.5'/><path d='M5.75 21h12.5'/>\
             <path d='M7.5 3v3.25C7.5 9.5 12 9.75 12 12s-4.5 2.5-4.5 5.75V21'/>\
             <path d='M16.5 3v3.25C16.5 9.5 12 9.75 12 12s4.5 2.5 4.5 5.75V21'/>"
        }
        Bank => {
            "<path d='M3.5 9.25 12 3.5l8.5 5.75Z'/><path d='M3.5 20.5h17'/>\
             <path d='M6 12.75v4.5'/><path d='M10 12.75v4.5'/><path d='M14 12.75v4.5'/>\
             <path d='M18 12.75v4.5'/>"
        }
        // A neck, a cone, and what is in it.
        Flask => {
            "<path d='M9 3.5h6'/>\
             <path d='M10 3.5v6L4.7 18.1A1.95 1.95 0 0 0 6.4 21h11.2a1.95 1.95 0 0 0 1.7-2.9L14 9.5v-6'/>\
             <path d='M7.6 15h8.8'/>"
        }
        // Two rows of fields, cut at different places.
        MemoryLayout => {
            "<rect x='3' y='4.5' width='18' height='15' rx='2'/><path d='M3 12h18'/>\
             <path d='M9 4.5V12'/><path d='M14.5 12v7.5'/>"
        }
        Breakpoint => "<circle cx='12' cy='12' r='6.5' fill='STROKE' stroke='none'/>",
        BreakpointIf => {
            "<circle cx='12' cy='12' r='8.5'/><path d='M8.8 10.2h6.4'/><path d='M8.8 13.8h6.4'/>"
        }
        // The box's corner left open for the arrow out of it.
        External => {
            "<path d='M14 4h6v6'/><path d='M20 4l-8.5 8.5'/>\
             <path d='M18.5 14v4a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V7.5a2 2 0 0 1 2-2h4'/>"
        }
        SplitView => "<rect width='18' height='18' x='3' y='3' rx='2'/><path d='M12 3v18'/>",
        Sync => {
            "<path d='M3.5 8 H20'/><path d='m15.75 3.75 4.25 4.25-4.25 4.25'/>\
             <path d='M20.5 16 H4'/><path d='m8.25 11.75-4.25 4.25 4.25 4.25'/>"
        }
        // As tall as the panels' frames, so the three stand alike in a menu.
        AppWindow => {
            "<rect width='18' height='18' x='3' y='3' rx='2'/><path d='M3 9h18'/>\
             <path d='M7 6h.01'/><path d='M10.5 6h.01'/>"
        }
        // The same frame and bar, so the two stand alike in a menu, and the
        // plus in the middle of the room under the bar.
        NewWindow => {
            "<rect width='18' height='18' x='3' y='3' rx='2'/><path d='M3 9h18'/>\
             <path d='M12 12v6'/><path d='M9 15h6'/>"
        }
    }
}

/// A window button's glyph, stroked in `color` at `size` logical px.
pub fn window_icon<'a, M: 'a>(glyph: WindowGlyph, color: Color, size: f32) -> Element<'a, M> {
    let body = match glyph {
        WindowGlyph::Minimize => "<path d='M0.5 5 H9.5'/>",
        WindowGlyph::Maximize => "<rect x='0.5' y='0.5' width='9' height='9' rx='1.2'/>",
        WindowGlyph::Restore => {
            "<rect x='0.5' y='2.5' width='7' height='7' rx='1'/>\
             <path d='M2.5 2.5 V1.5 A1 1 0 0 1 3.5 0.5 H8.5 A1 1 0 0 1 9.5 1.5 V6.5 A1 1 0 0 1 8.5 7.5 H7.5'/>"
        }
        WindowGlyph::Close => "<path d='M0.5 0.5 L9.5 9.5'/><path d='M9.5 0.5 L0.5 9.5'/>",
    };
    let doc = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 10 10' fill='none' stroke='{}' \
         stroke-width='1' stroke-linecap='round' stroke-linejoin='round'>{body}</svg>",
        hex(color),
    );
    svg(svg::Handle::from_memory(doc.into_bytes()))
        .width(size)
        .height(size)
        .into()
}

/// A ring in `color`, faint but for a quarter of it: what turns round a
/// mark at work that cannot turn itself (see `ui::meter::ringed`). Drawn in
/// the glyphs' 24-unit grid, its line as wide as theirs at [`RING_GLYPH`]
/// of its width.
pub fn ring(color: Color) -> svg::Handle {
    let stroke = hex(color);
    let width = STROKE * RING_GLYPH;
    let doc = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='{stroke}' \
         stroke-width='{width}' stroke-linecap='round'>\
         <circle cx='12' cy='12' r='11' stroke-opacity='0.3'/>\
         <path d='M12 1a11 11 0 0 1 11 11'/></svg>",
    );
    svg::Handle::from_memory(doc.into_bytes())
}

/// How wide a glyph is drawn in a [`ring`], as a part of the ring's width.
pub const RING_GLYPH: f32 = 2.0 / 3.0;

/// `iced::Color` → `#rrggbb`.
fn hex(c: Color) -> String {
    let u = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", u(c.r), u(c.g), u(c.b))
}

/// `glyph` in `color` at `size`, framed by `view` — its left, top and side
/// in the glyph's 24-unit grid — in place of the whole grid: a glyph drawn
/// small in its grid filled out as one drawn large is. Its stroke stays
/// as wide as [`icon`] draws it at `size`, however tight the frame.
pub fn icon_framed<'a, M: 'a>(
    glyph: Glyph,
    color: Color,
    size: f32,
    view: [f32; 3],
) -> Element<'a, M> {
    icon_framed_faded(glyph, color, size, view, 1.0)
}

/// [`icon_framed`] faded to `opacity`, as [`icon_faded`] fades [`icon`].
pub fn icon_framed_faded<'a, M: 'a>(
    glyph: Glyph,
    color: Color,
    size: f32,
    view: [f32; 3],
    opacity: f32,
) -> Element<'a, M> {
    svg(handle_framed(glyph, color, view))
        .width(size)
        .height(size)
        .opacity(opacity)
        .into()
}

/// `glyph` in `color` framed by `view`, as an image to draw: what
/// [`icon_framed`] shows.
pub fn handle_framed(glyph: Glyph, color: Color, view: [f32; 3]) -> svg::Handle {
    let stroke = hex(color);
    let [x, y, side] = view;
    let doc = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='{x} {y} {side} {side}' fill='none' \
         stroke='{stroke}' stroke-width='{width}' stroke-linecap='round' stroke-linejoin='round'>{}</svg>",
        body(glyph).replace("STROKE", &stroke),
        width = STROKE * side / 24.0,
    );
    svg::Handle::from_memory(doc.into_bytes())
}

/// A glyph's stroke in its 24-unit grid.
pub const STROKE: f32 = 1.9;

/// A square icon widget: `glyph` stroked in `color` at `size` logical px.
pub fn icon<'a, M: 'a>(glyph: Glyph, color: Color, size: f32) -> Element<'a, M> {
    svg(handle(glyph, color)).width(size).height(size).into()
}

/// [`icon`] faded to `opacity`: a control that can do nothing now, drawn
/// so — `color` alone could not say it (the stroke's colour is set in the
/// image, and a button's disabled style never reached it).
pub fn icon_faded<'a, M: 'a>(
    glyph: Glyph,
    color: Color,
    size: f32,
    opacity: f32,
) -> Element<'a, M> {
    svg(handle(glyph, color))
        .width(size)
        .height(size)
        .opacity(opacity)
        .into()
}

/// `glyph` in `color`, as an image to draw: what [`icon`] shows.
pub fn handle(glyph: Glyph, color: Color) -> svg::Handle {
    let stroke = hex(color);
    let doc = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='{stroke}' \
         stroke-width='{STROKE}' stroke-linecap='round' stroke-linejoin='round'>{}</svg>",
        body(glyph).replace("STROKE", &stroke),
    );
    svg::Handle::from_memory(doc.into_bytes())
}
