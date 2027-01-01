//! The interactive tutorial: a guided overlay tour of Clew's features, on
//! Tea Shop, a small project Clew ships for it (`crate::app::tour_sample`).
//! A sheet first gets the tour ready, one step at a time: a language model
//! (needed), Semantic search (up to the reader); the sample is written
//! meanwhile, and opened — in a window of its own when this one has a
//! project — with its language server and its explanations set up. The
//! tour itself is chapters, in the order one comes to know a project; each
//! step points at a region of the layout and shows its feature live, with
//! real Messages, on the sample's code. The overlay view lives in
//! `crate::ui`.
//!
//! Its messages, [`TutorialMsg`], arrive through `App::update_tutorial`.

use crate::app::prelude::*;
use crate::app::setup::Census;
use crate::app::tour_sample::Placed;
use crate::keymap::Action;
use crate::ui::StripTool;
use crate::*;

/// Whether `message` is one a ⋯-menu row emits — picking any row dismisses
/// the menu. Covers every row of `ui::TOOLS_MENU_ROWS` (a test walks them
/// all), so the dismissal cannot drift from the menu the way the old partial
/// whitelist in the dispatcher did.
pub(crate) fn closes_tools_menu(message: &Message) -> bool {
    matches!(
        message,
        Message::Tutorial(TutorialMsg::Start)
            | Message::Explain(ExplainMsg::Cancel)
            | Message::Settings(SettingsMsg::Open | SettingsMsg::OpenAt(_) | SettingsMsg::NeedKey)
            | Message::Explain(ExplainMsg::Project)
            | Message::Project(ProjectMsg::SetupShow(_))
            | Message::Window(WindowMsg::OpenShortcuts)
            | Message::Glossary(GlossaryMsg::Open)
    )
}

/// What of the window a step lights, for the spotlight to frame
/// (`ui::tutorial::hole_of`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    /// Nothing — a card in the middle (the welcome, the last card).
    Center,
    /// The left sidebar.
    Sidebar,
    /// The sheet, with the page a step opened over the code.
    Page,
    /// The dialog a project's graph is in.
    Graph,
    /// The code, and the margin where it shows.
    Code,
    /// The code alone.
    Main,
    /// The margin beside the code, with its notes.
    RightTop,
    /// The bottom panel, where runs are.
    Panel,
    /// Ask's card.
    Ask,
    /// Fake Run's sheet.
    FakeSheet,
    /// "Why Is This Here?" in the code's menu.
    WhyRow,
    /// The opened View menu of reading aids. Steps using this open it.
    ViewMenu,
    /// The whole window, nothing dimmed: Jump Mode's codes are all over it.
    Window,
    /// The strip's tools from one to another (one: the same twice).
    Tools(StripTool, StripTool),
    /// Back and Forward, in the top bar.
    Arrows,
    /// The file tools at the top of the sheet (Explain, Skim, Diff, Time
    /// Travel, View).
    FileTools,
}

/// A chapter of the tour: the steps under one heading, in the order a
/// reader comes to know a project — the whole of it, running it and asking
/// about it, all on the strip; then, on the left, finding a way round it,
/// following its code, reading one file, its history, and keeping one's
/// place in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chapter {
    /// The welcome, before the first chapter.
    Welcome,
    BigPicture,
    Run,
    Ask,
    FindYourWay,
    Follow,
    Read,
    History,
    KeepYourPlace,
    /// The last card, after the last chapter.
    Done,
}

impl Chapter {
    /// Its heading, in English (shown through `crate::i18n::lookup`); none
    /// for the welcome and the last card.
    pub fn title(self) -> Option<&'static str> {
        Some(match self {
            Chapter::Welcome | Chapter::Done => return None,
            Chapter::BigPicture => tr_noop!("The Big Picture"),
            Chapter::FindYourWay => tr_noop!("Find Your Way"),
            Chapter::Read => tr_noop!("Read the Code"),
            Chapter::Follow => tr_noop!("Follow the Code"),
            Chapter::Ask => tr_noop!("Ask"),
            Chapter::History => tr_noop!("How It Came to Be"),
            Chapter::KeepYourPlace => tr_noop!("Keep Your Place"),
            Chapter::Run => tr_noop!("Run It"),
        })
    }
}

/// Where a step puts the caret: on `name`, in the first line of the
/// sample's file `rel` that holds `line_has`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub rel: &'static str,
    pub line_has: &'static str,
    pub name: &'static str,
}

/// One step of the tour.
pub struct TutStep {
    pub chapter: Chapter,
    pub title: String,
    pub body: String,
    /// What it shows.
    pub anchor: Anchor,
    /// What is pointed at with it: where on the window it is opened from,
    /// or the one part of it the step is about.
    pub from: Option<Anchor>,
    /// Messages dispatched when the step is shown, to show the feature
    /// live.
    pub demos: Vec<Message>,
    /// Where the caret goes first, in the sample.
    pub place: Option<Place>,
    /// Dispatched once the caret is there: what the step shows of the code
    /// at it (who calls the function, say).
    pub then: Vec<Message>,
}

impl TutStep {
    fn new(chapter: Chapter, title: &str, body: &str, anchor: Anchor) -> Self {
        Self {
            chapter,
            title: title.into(),
            body: body.into(),
            anchor,
            from: None,
            demos: Vec::new(),
            place: None,
            then: Vec::new(),
        }
    }
    /// Points at where it is opened from, or at a part of it.
    fn from(mut self, from: Anchor) -> Self {
        self.from = Some(from);
        self
    }
    /// Lights `tool` on the strip, which opens it.
    fn tool(self, tool: StripTool) -> Self {
        self.from(Anchor::Tools(tool, tool))
    }
    /// Adds a Message dispatched when the step is shown.
    fn demo(mut self, msg: Message) -> Self {
        self.demos.push(msg);
        self
    }
    /// Puts the caret on `name` in `rel`, on the line holding `line_has`.
    fn at(mut self, rel: &'static str, line_has: &'static str, name: &'static str) -> Self {
        self.place = Some(Place {
            rel,
            line_has,
            name,
        });
        self
    }
    /// What to show once the caret is in place.
    fn then(mut self, msg: Message) -> Self {
        self.then.push(msg);
        self
    }
}

/// The sample's file most steps read: what an order costs.
const PRICING: &str = crate::app::tour_sample::FIXED_FILE;
/// Where an order is checked out.
const CHECKOUT: &str = "teashop/checkout.py";
/// The file with something wrong in it.
const HURRIED: &str = crate::app::tour_sample::HURRIED_FILE;

/// How many of the tour's steps have a page written as they open it, a
/// call each: the Architecture's and the Roadmap's.
pub(crate) const PAGES_WRITTEN: usize = 2;

/// How wide the sidebar is for the tour, where the window has room: the
/// card stands over it, clear of the page or the code it is about. It lay
/// over the middle of them.
pub(crate) const TOUR_SIDEBAR_W: f32 = 368.0;
/// The least a page beside it is left.
const TOUR_PAGE_MIN_W: f32 = 560.0;

/// The tour script, on Tea Shop (`crate::app::tour_sample`). Every step
/// opens what it is about, on the shop's own code, and lights it with what
/// opens it: a step that only lit an icon left the reader looking at an
/// empty window. The history chapter is left out when the sample was
/// written without its history (no git to write it with).
pub(crate) fn steps(app: &App) -> Vec<TutStep> {
    use Chapter as C;
    let tab = |t: SidebarTab| Message::Window(WindowMsg::SidebarTabPicked(t));
    let graph = |g: Overlay| Message::Graph(GraphMsg::OpenOverlay(g));
    let history = app.tour_sample.as_ref().is_none_or(|s| s.history);
    // The shortcuts it names, as they are set.
    let keys = |action| app.keymap.chord(action).caps();

    // The window once round: the strip from its top down (the whole
    // project, running it, what Clew can tell of it), then across to the
    // left and in — finding a way round, following the code, reading one
    // file, one line's history — and last, keeping one's place. It went to
    // the strip, away and back to it again.
    let mut v = vec![
        TutStep::new(
            C::Welcome,
            tr!("Welcome to Clew"),
            tr!(
                "Clew is for reading code. To change it, use your coding assistant, and Clew keeps up. This tour goes through Tea Shop, a small online shop, from the whole project down to why one line is there."
            ),
            Anchor::Center,
        ),
        // -- The big picture ------------------------------------------------
        TutStep::new(
            C::BigPicture,
            tr!("Start with the Overview"),
            tr!(
                "What the project does and how it works, written from its code. In a project you don't know, read this first."
            ),
            Anchor::Page,
        )
        .tool(StripTool::Overview)
        .demo(Message::Overview(OverviewMsg::Show)),
        TutStep::new(
            C::BigPicture,
            tr!("The Architecture"),
            tr!(
                "The project's parts, and how they work together. Click a part to read about it, and click it again to go inside."
            ),
            Anchor::Page,
        )
        .tool(StripTool::Architecture)
        .demo(Message::Arch(ArchMsg::Show)),
        TutStep::new(
            C::BigPicture,
            tr!("The Roadmap"),
            tr!(
                "Which files to read first, and why. It fills in as you tick off what you've understood."
            ),
            Anchor::Page,
        )
        .tool(StripTool::Roadmap)
        .demo(Message::Road(RoadMsg::Show)),
        TutStep::new(
            C::BigPicture,
            tr!("Weak Spots"),
            tr!(
                "Code that may hide a bug, the worst first. import_prices() ignores every error it meets, so it's listed here."
            ),
            Anchor::Page,
        )
        .tool(StripTool::WeakSpots)
        .demo(Message::Weak(WeakMsg::Show)),
        TutStep::new(
            C::BigPicture,
            tr!("Its Own Words"),
            tr!(
                "The glossary lists the names the project uses, such as Order and Discount, and what each one means."
            ),
            Anchor::Page,
        )
        .tool(StripTool::Glossary)
        .demo(Message::Glossary(GlossaryMsg::Open)),
        TutStep::new(
            C::BigPicture,
            tr!("The Call Graph"),
            tr!(
                "Every function, and what it calls. Click one to see what it does and what it's linked to."
            ),
            Anchor::Graph,
        )
        .tool(StripTool::CallGraph)
        .demo(graph(Overlay::ProjectCalls)),
        TutStep::new(
            C::BigPicture,
            tr!("Imports, Types and Tables"),
            tr!(
                "Three more graphs: which file imports which, how the types build on each other, and what else the code holds, such as these tables from schema.sql."
            ),
            Anchor::Graph,
        )
        .from(Anchor::Tools(
            StripTool::ImportGraph,
            StripTool::ProjectMaps,
        ))
        .demo(graph(Overlay::ProjectMaps)),
        // -- Run it ---------------------------------------------------------
        TutStep::new(
            C::Run,
            tr!("Run and Debug"),
            tr!(
                "Run main.py to its end, or debug it: stop at a breakpoint and see what every variable holds. Both open down here."
            ),
            Anchor::Panel,
        )
        .from(Anchor::Tools(StripTool::Run, StripTool::FakeDebug))
        .demo(Message::Window(WindowMsg::ShowDebugPanel))
        .at(CHECKOUT, "def checkout(", "checkout"),
        TutStep::new(
            C::Run,
            tr!("Fake Run"),
            tr!(
                "Say in your own words what a function is given, and the AI works out what it does, line by line. Nothing is really run."
            ),
            Anchor::FakeSheet,
        )
        .tool(StripTool::FakeRun)
        .at(PRICING, "def discounts(", "discounts")
        .then(Message::Fake(FakeMsg::AtCaret { debug: false }))
        .then(Message::Fake(FakeMsg::Field(
            0,
            tr!("Ada, a member, buys 3 tins of Sencha and 2 of Earl Grey").into(),
        ))),
        // -- Ask ------------------------------------------------------------
        TutStep::new(
            C::Ask,
            tr!("Ask Clew"),
            tr!(
                "Ask anything about the project, such as “Why is tax worked out after discounts?”. Clew answers from its code and shows you where."
            ),
            Anchor::Ask,
        )
        .tool(StripTool::Ask)
        .demo(Message::Ask(AskMsg::Open)),
        TutStep::new(
            C::Ask,
            tr!("Speak Mode"),
            &tr!(
                "Press {keys} and say what you want, such as “open receipts” or “what does checkout do?”. Clew does it, or answers out loud. Say “Bye, Clew” to stop.",
                keys = keys(Action::Voice)
            ),
            Anchor::Ask,
        )
        .demo(Message::Ask(AskMsg::Open)),
        // -- Find your way --------------------------------------------------
        TutStep::new(
            C::FindYourWay,
            tr!("Files and Their Outline"),
            tr!(
                "The first tab has every file. This one, the Outline, has every function and class of the file you're reading. Click one to go to it."
            ),
            Anchor::Sidebar,
        )
        .demo(tab(SidebarTab::Outline))
        .at(PRICING, "def total(", "total"),
        TutStep::new(
            C::FindYourWay,
            tr!("Search the Project"),
            tr!(
                "Find a word or a pattern in every file, such as TAX_RATE. The next tab, Semantic Search, finds code by what it does, even if you can't name it."
            ),
            Anchor::Sidebar,
        )
        .demo(tab(SidebarTab::Search))
        .demo(Message::Nav(NavMsg::SearchQueryChanged("TAX_RATE".into())))
        .demo(Message::Nav(NavMsg::SearchSubmitted)),
        {
            let walk = TutStep::new(
                C::FindYourWay,
                tr!("Walk Through a Topic"),
                tr!(
                    "Name a topic, such as “checkout”, and Clew walks you through the code that does it, one stop at a time."
                ),
                Anchor::Sidebar,
            )
            .demo(tab(SidebarTab::Walk))
            .demo(Message::Walk(WalkMsg::InputChanged(
                tr!("checkout").into(),
            )));
            // Its field on a topic for a new one, not on a search of none.
            match app.walk_ui.mode {
                WalkMode::Walk => walk,
                WalkMode::Search => walk.demo(Message::Walk(WalkMsg::ToggleMode)),
            }
        },
        TutStep::new(
            C::FindYourWay,
            tr!("Jump Mode"),
            &tr!(
                "Press {keys}, and everything you can click gets a short code. Type a code to click it, without the mouse.",
                keys = keys(Action::Jump)
            ),
            Anchor::Window,
        )
        .at(PRICING, "def total(", "total"),
        // -- Follow the code ------------------------------------------------
        TutStep::new(
            C::Follow,
            tr!("Who Calls What"),
            tr!(
                "Everything that calls total(). Open one to see what calls it, up to the API's place_order(). On any name, type gc for this, gd to go to where it's defined, and gr for everywhere it's used."
            ),
            Anchor::Sidebar,
        )
        .demo(tab(SidebarTab::Calls))
        .at(PRICING, "def total(", "total")
        .then(Message::Calls(CallsMsg::Requested)),
        TutStep::new(
            C::Follow,
            tr!("Value Flow"),
            &tr!(
                "Where a value comes from, and where it goes. Press {keys} on any name to follow it, as discounted is followed here.",
                keys = keys(Action::TraceValue)
            ),
            Anchor::Sidebar,
        )
        .demo(tab(SidebarTab::Flow))
        .at(PRICING, "discounted = ", "discounted")
        .then(Message::Flow(FlowMsg::AtCursor)),
        // -- Read -----------------------------------------------------------
        TutStep::new(
            C::Read,
            tr!("Explanations Beside the Code"),
            tr!(
                "Each function's explanation sits level with its code. Clew wrote these with your model when the tour started."
            ),
            Anchor::Code,
        )
        .from(Anchor::RightTop)
        .at(PRICING, "def total(", "total"),
        TutStep::new(
            C::Read,
            tr!("Tools for This File"),
            tr!(
                "Explain the whole file, skim it, see what changed in it, or go back through its history. The View menu has more help, such as the type of each name and who last changed a line."
            ),
            Anchor::ViewMenu,
        )
        .from(Anchor::FileTools)
        .at(PRICING, "def total(", "total"),
        TutStep::new(
            C::Read,
            tr!("Diagnosis"),
            tr!(
                "The mistakes your language's own tools find, in every file. Press F8 to go to the next one."
            ),
            Anchor::Sidebar,
        )
        .demo(tab(SidebarTab::Problems))
        .at(HURRIED, "print(", "name"),
    ];
    if history {
        let past = match app.tour_sample.as_ref().and_then(|s| s.before_fix.clone()) {
            Some(sha) => Message::Tutorial(TutorialMsg::Past(sha)),
            None => Message::TimeTravel(TimeTravelMsg::Start { symbol: true }),
        };
        v.extend([
            TutStep::new(
                C::History,
                tr!("Why Is This Here?"),
                tr!(
                    "Right-click a line and choose this to learn why it was written. This one came with the fix that taxes the discounted amount, not the whole subtotal."
                ),
                Anchor::Code,
            )
            .from(Anchor::WhyRow)
            .at(PRICING, "discounted = ", "discounted")
            .then(Message::Tutorial(TutorialMsg::CodeMenu)),
            TutStep::new(
                C::History,
                tr!("Time Travel"),
                tr!(
                    "Step back through how a file or one function came to be. Here is total() before that fix, when it taxed the whole subtotal."
                ),
                Anchor::Code,
            )
            .at(PRICING, "discounted = ", "discounted")
            .then(past),
        ]);
    }
    v.extend([
        // -- Keep your place ------------------------------------------------
        TutStep::new(
            C::KeepYourPlace,
            tr!("Your Trail"),
            tr!(
                "Everywhere you've been, so you can always find your way back. The arrows at the top go back and forward along it."
            ),
            Anchor::Sidebar,
        )
        .from(Anchor::Arrows)
        .demo(tab(SidebarTab::Trail)),
        TutStep::new(
            C::KeepYourPlace,
            tr!("Your Progress"),
            tr!(
                "Tick off each function and class you've understood, and the Roadmap fills in. Right-click any line to leave yourself a note on it."
            ),
            Anchor::Sidebar,
        )
        .demo(tab(SidebarTab::Progress))
        .at(PRICING, "def total(", "total"),
        // Where a project is opened: the menu bar's File menu on macOS,
        // which has no ☰ — that is Windows' and Linux's app menu.
        TutStep::new(
            C::Done,
            tr!("Your Turn"),
            if crate::ui::MAC_CHROME {
                tr!(
                    "Open your own project from File › Open Folder… in the menu bar. Tea Shop stays in this window to try things on, and the tour is in Help whenever you want it again."
                )
            } else {
                tr!(
                    "Open your own project from the ☰ menu. Tea Shop stays in this window to try things on, and the tour is in Help whenever you want it again."
                )
            },
            Anchor::Center,
        ),
    ]);
    v
}

/// The chapters of `script`, in order, each with the step it begins at and
/// how many it has: the card's progress, a part for each.
pub(crate) fn chapters(script: &[TutStep]) -> Vec<(Chapter, usize, usize)> {
    let mut found: Vec<(Chapter, usize, usize)> = Vec::new();
    for (at, step) in script.iter().enumerate() {
        match found.last_mut() {
            Some((chapter, _, many)) if *chapter == step.chapter => *many += 1,
            _ => found.push((step.chapter, at, 1)),
        }
    }
    found
}

/// The tour, ready to begin: the sample written, and what opening it sets
/// up — the language servers to fetch for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TourStart {
    pub sample: Placed,
    pub fetch: Vec<(String, crate::app::setup::Fetch)>,
}

/// The sheet before the tour: what it needs, one step at a time, and the
/// sample it runs on as it is written.
#[derive(Debug, Clone, Default)]
pub struct TourPrep {
    /// The sample, once written, and what a look at it found (its servers,
    /// what explaining it takes) — or why it could not be written.
    pub sample: Option<Result<(Placed, Census), String>>,
    /// Semantic search, passed over for this tour.
    pub skip_embeddings: bool,
}

/// One thing the tour needs, as the sheet before it lists them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    /// A language model: the tour cannot start without one.
    Model,
    /// Embeddings, for Semantic search: the tour can do without.
    Embeddings,
    /// The sample's language server: set up as the tour starts.
    Server,
}

impl TourPrep {
    /// Whether `need` is met (or, for one the tour can do without, passed
    /// over).
    pub fn met(&self, app: &App, need: Need) -> bool {
        match need {
            // A key, and the model it is for answered: a key alone set up
            // the tour's calls, and every one failed where nothing answered.
            Need::Model => {
                app.llm_available
                    && matches!(
                        app.model_check.result,
                        crate::app::state::ConnectionTest::Answered(_)
                    )
            }
            Need::Embeddings => app.embed_available || self.skip_embeddings,
            // Nothing to ask: what the server takes is fetched as the tour
            // starts. Met once the look says what that is.
            Need::Server => matches!(self.sample, Some(Ok(_))),
        }
    }

    /// The step the sheet is on: the first need not met, in order.
    pub fn current(&self, app: &App) -> Option<Need> {
        [Need::Model, Need::Embeddings, Need::Server]
            .into_iter()
            .find(|need| !self.met(app, *need))
    }

    /// Whether the tour can start: a model, and the sample written.
    pub fn ready(&self, app: &App) -> bool {
        self.met(app, Need::Model) && matches!(self.sample, Some(Ok(_)))
    }
}

/// The layout a tour began from ([`App::on_tutorial_exit`] gives it back).
#[derive(Debug, Clone)]
pub(crate) struct TourLayout {
    sidebar_width: f32,
    left: bool,
    right: bool,
    bottom: bool,
    ask: AskView,
    sidebar: SidebarTab,
    /// The page over the code: the tour left the last it showed — the
    /// statistics.
    page: OpenPage,
    /// The file being read and the line, and the trail to it: the tour's
    /// files were left open, and in the trail.
    reading: Option<(PathBuf, Option<usize>)>,
    trail: crate::history::History,
}

/// The page drawn over the code, if one is: the project's own, a doc page,
/// a plugin's.
#[derive(Debug, Clone, Default)]
struct OpenPage {
    overview: bool,
    arch: bool,
    road: bool,
    stats: bool,
    weak: bool,
    glossary: bool,
    docs: Option<crate::DocPage>,
    plugin: Option<crate::app::plugins::PluginPage>,
}

impl App {
    /// The page over the code now.
    fn open_page(&self) -> OpenPage {
        OpenPage {
            overview: self.proj.overview.showing,
            arch: self.proj.arch.showing,
            road: self.proj.road.showing,
            stats: self.proj.stats.showing,
            weak: self.proj.weak.showing,
            glossary: self.proj.glossary.showing,
            docs: self.proj.docs.page.clone(),
            plugin: self.proj.plugin_page.clone(),
        }
    }

    /// Show `page` over the code, and no other: none for the code itself.
    fn set_open_page(&mut self, page: OpenPage) {
        self.proj.overview.showing = page.overview;
        self.proj.arch.showing = page.arch;
        self.proj.road.showing = page.road;
        self.proj.stats.showing = page.stats;
        self.proj.weak.showing = page.weak;
        self.proj.glossary.showing = page.glossary;
        self.proj.docs.page = page.docs;
        self.proj.plugin_page = page.plugin;
    }

    /// Put away what a step of the tour opened over the window, for the
    /// next or the reader's own: its page, its graph, its sheet, its menu,
    /// its file's past.
    fn put_away_the_tours(&mut self) -> Task<Message> {
        self.close_menus();
        self.proj.context_menu = None;
        self.set_open_page(OpenPage::default());
        let mut tasks = Vec::new();
        if self.proj.overlay.is_some() {
            tasks.push(self.update(Message::Graph(GraphMsg::CloseOverlay)));
        }
        if self.proj.fake.sheet.is_some() {
            tasks.push(self.update(Message::Fake(FakeMsg::CloseSheet)));
        }
        if self.proj.time_travel.is_some() || self.proj.time_start.is_some() {
            tasks.push(self.update(Message::TimeTravel(TimeTravelMsg::Exit)));
        }
        Task::batch(tasks)
    }
}

impl App {
    /// The tour, asked for (from Help, the ⋯ menu, the welcome page): the
    /// sheet that gets it ready first, while the sample is written.
    pub(crate) fn on_tour_prepare(&mut self) -> Task<Message> {
        if self.tutorial.is_some() {
            return Task::none();
        }
        self.tour_prep = Some(TourPrep::default());
        self.write_sample()
    }

    /// Write the sample (see `crate::app::tour_sample`) off the UI thread,
    /// and look at it as a first open would: the servers it needs, what
    /// explaining it takes.
    fn write_sample(&mut self) -> Task<Message> {
        let Some(data) = clew_core::lsp::store::data_root() else {
            if let Some(prep) = self.tour_prep.as_mut() {
                prep.sample = Some(Err(tr!("Clew has no folder to keep its data in.").into()));
            }
            return Task::none();
        };
        let look = self.server_look(&data);
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let placed = crate::app::tour_sample::place(&data.join("tour"))?;
                    let census = crate::app::setup::census(&placed.root, None, &look, None);
                    Ok((placed, census))
                })
                .await
                .unwrap_or_else(|e| Err(e.to_string()))
            },
            |written| Message::Tutorial(TutorialMsg::SampleWritten(written)),
        )
    }

    /// The sample is written (or could not be).
    pub(crate) fn on_sample_written(
        &mut self,
        written: Result<(Placed, Census), String>,
    ) -> Task<Message> {
        if let Some(prep) = self.tour_prep.as_mut() {
            prep.sample = Some(written);
        }
        Task::none()
    }

    /// The sheet's Start the Tour: on the sample, here when this window has
    /// nothing open (and is on this computer), else in a window of its own
    /// — the project open here stays as it is.
    pub(crate) fn on_tour_go(&mut self) -> Task<Message> {
        let Some(prep) = self.tour_prep.as_ref().filter(|p| p.ready(self)) else {
            return Task::none();
        };
        let Some(Ok((sample, census))) = prep.sample.clone() else {
            return Task::none();
        };
        self.tour_prep = None;
        let start = TourStart {
            sample,
            fetch: census
                .servers
                .iter()
                .filter(|s| s.fetch.fetches())
                .map(|s| (s.language.clone(), s.fetch.clone()))
                .collect(),
        };
        let here = self.proj.project.is_none()
            && !self.scanning
            && self.pending_consent.is_none()
            && !self.connection.is_remote();
        if here {
            self.begin_tour_in(start)
        } else {
            // The shell opens the window (`shell::update`).
            Task::done(Message::Tutorial(TutorialMsg::InNewWindow(start)))
        }
    }

    /// Open the sample in this window, and begin the tour once it is open
    /// (see [`App::begin_tour_when_open`]). Clew wrote it, so it is opened
    /// without the question a project is asked on its first open; what that
    /// question would set up — its language servers, its explanations — is
    /// set up as the tour begins.
    pub(crate) fn begin_tour_in(&mut self, start: TourStart) -> Task<Message> {
        let root = start.sample.root.clone();
        if let Err(e) = self.trust.update(|t| t.trust_root(None, &root)) {
            self.status = tr!("Cannot record consent: {error}", error = e);
            return Task::none();
        }
        self.pending_setup = Some(crate::app::setup::SetupIntent {
            root: root.clone(),
            fetch: start.fetch,
            explain: self.llm_available,
            servers_not_now: false,
        });
        self.tour_sample = Some(start.sample);
        self.request_open(root)
    }

    /// The tour begins once the sample it waits for is open and set up:
    /// called as that setup is carried out, which is once — the sample
    /// opened again later is not toured again unasked.
    pub(crate) fn begin_tour_when_open(&mut self) -> Task<Message> {
        let open = self.proj.project.as_ref().map(|p| &p.root);
        let waiting = self
            .tour_sample
            .as_ref()
            .is_some_and(|s| Some(&s.root) == open);
        if !waiting || self.tutorial.is_some() {
            return Task::none();
        }
        self.on_tutorial_start()
    }

    /// Begin the tour at step 0, on what is open.
    pub(crate) fn on_tutorial_start(&mut self) -> Task<Message> {
        // The tour holds the keys: no ring over it.
        let _ = self.end_ring(false);
        // The reader's own layout, to give back at the end (a tour started
        // again while one runs keeps the first one's).
        if self.tutorial.is_none() {
            let line_h = self.line_height();
            let reading = self.active_viewer().map(|v| {
                let line = match v.caret {
                    Some((line, _)) => line + 1,
                    None => (v.scroll_y / line_h.max(1.0)) as usize + 1,
                };
                (v.abs.clone(), Some(line))
            });
            self.tutorial_layout = Some(TourLayout {
                sidebar_width: self.sidebar_width,
                left: self.show_left_sidebar,
                right: self.show_right_panel,
                bottom: self.show_bottom,
                ask: self.ask_view,
                sidebar: self.sidebar,
                page: self.open_page(),
                reading,
                trail: self.proj.history.clone(),
            });
        }
        self.tutorial = Some(0);
        self.apply_tutorial_demo()
    }

    /// Advance / rewind the tour. Stepping past the last step ends it.
    pub(crate) fn on_tutorial_step(&mut self, delta: i32) -> Task<Message> {
        let Some(cur) = self.tutorial else {
            return Task::none();
        };
        let total = steps(self).len() as i32;
        let next = cur as i32 + delta;
        if next < 0 {
            return Task::none();
        }
        if next >= total {
            return self.on_tutorial_exit();
        }
        self.tutorial = Some(next as usize);
        self.apply_tutorial_demo()
    }

    /// Go to step `to` of the tour: a chapter's first, pressed on the card.
    pub(crate) fn on_tutorial_goto(&mut self, to: usize) -> Task<Message> {
        match self.tutorial {
            Some(at) => self.on_tutorial_step(to as i32 - at as i32),
            None => Task::none(),
        }
    }

    /// End the tour, the reader's layout as it was before it: each step set
    /// the whole layout its spotlight needed, and the last one's stayed —
    /// the margin hidden, the sidebar on another view, a menu open.
    pub(crate) fn on_tutorial_exit(&mut self) -> Task<Message> {
        self.tutorial = None;
        self.tour_then = None;
        // (None kept: no step was shown, and what is open is the reader's.)
        let Some(layout) = self.tutorial_layout.take() else {
            return Task::none();
        };
        let away = self.put_away_the_tours();
        self.sidebar_width = layout.sidebar_width;
        self.show_left_sidebar = layout.left;
        self.show_right_panel = layout.right;
        self.show_bottom = layout.bottom;
        self.ask_view = layout.ask;
        self.sidebar = layout.sidebar;
        // The reader's place, as it was: the file and line, and the trail
        // to them — none of the tour's files in it — then the page over
        // them, if one was.
        self.proj.history.restore(layout.trail);
        let back = match layout.reading {
            Some((abs, line)) if self.active_viewer().is_none_or(|v| v.abs != abs) => {
                self.open_file(abs, line, false)
            }
            _ => Task::none(),
        };
        self.set_open_page(layout.page);
        Task::batch([away, back])
    }

    /// Set the whole layout this step needs, then run its `demo` (if any) so the
    /// feature shows live.
    ///
    /// The layout is set in full every step — not just "open what this step
    /// points at" — so the structure is deterministic whether you arrive by Next
    /// or Back. A panel a step does not use is closed, not left open by an
    /// earlier step (e.g. the outline step must not still show the bottom panel a
    /// later Ask/Debug step opened, which would also throw off its spotlight).
    fn apply_tutorial_demo(&mut self) -> Task<Message> {
        let Some(step) = self.tutorial else {
            return Task::none();
        };
        let Some(TutStep {
            anchor,
            demos,
            place,
            then,
            ..
        }) = steps(self).into_iter().nth(step)
        else {
            return Task::none();
        };
        let demos_has = |pick: fn(&Message) -> bool| demos.iter().any(pick);
        // What the step before opened is put away, whichever it was.
        let mut tasks = vec![self.put_away_the_tours()];
        // The sidebar is always there, as wide as the card over it where
        // the window has room. The margin is shown only for the step about
        // it, so the reader is uncluttered before and after; the bottom
        // panel, only for the step that opens it.
        self.show_left_sidebar = true;
        let beside = self.window_width - crate::ui::STRIP_W - crate::ui::SHEET_GAP;
        if beside - TOUR_SIDEBAR_W >= TOUR_PAGE_MIN_W {
            self.sidebar_width = self.sidebar_width.max(TOUR_SIDEBAR_W);
        } else if let Some(layout) = &self.tutorial_layout {
            self.sidebar_width = layout.sidebar_width;
        }
        // (Its explanations: the one step about the code and its margin
        // that opens nothing else over them.)
        self.show_right_panel = anchor == Anchor::Code && then.is_empty();
        self.show_bottom = anchor == Anchor::Panel;
        self.ask_view = if anchor == Anchor::Ask {
            AskView::Compact
        } else {
            AskView::Hidden
        };
        self.show_view_menu = anchor == Anchor::ViewMenu;

        // Steps that feature a sidebar tab select it through their demo; every
        // other step resets the sidebar to the file tree, so a tab a later step
        // opened does not linger when you step back to an earlier one.
        if !demos_has(|m| matches!(m, Message::Window(WindowMsg::SidebarTabPicked(_)))) {
            self.sidebar = SidebarTab::Files;
        }
        for msg in demos {
            tasks.push(self.update(msg));
        }
        self.tour_then = None;
        if let Some(place) = place {
            tasks.push(self.tour_place(place, then));
        }
        // No text field may hold the keyboard while the tour runs: one that
        // did (the SEARCH box, or the FIND box in its place) took the → and
        // Enter that move the tour, so it could not be stepped by keyboard.
        // Focusing an id no widget has unfocuses every one.
        tasks.push(operation::focus(iced::widget::Id::new(
            "tutorial-holds-no-focus",
        )));
        Task::batch(tasks)
    }
}

impl App {
    /// Put the caret where `place` says, in the sample open in this window,
    /// and once it is there, `then`: at once when the file is on screen
    /// already, else when its load lands (`App::on_file_loaded`).
    fn tour_place(&mut self, place: Place, then: Vec<Message>) -> Task<Message> {
        let Some(root) = self.proj.project.as_ref().map(|p| p.root.clone()) else {
            return Task::none();
        };
        let abs = root.join(place.rel);
        let Some(line) = crate::app::tour_sample::line_of(place.rel, place.line_has) else {
            return Task::none();
        };
        self.proj.landing_next = Some((
            abs.clone(),
            line - 1,
            crate::app::state::LandingAt::Name(place.name.to_string()),
        ));
        // On the trail, which a step shows; it is the reader's own again
        // when the tour ends.
        let opened = self.open_file(abs.clone(), Some(line), true);
        // Its functions come a moment after its text, and what a step shows
        // is of one of them.
        let loading = self.proj.link.pane_pending[self.proj.active].is_some();
        if loading || self.active_viewer().is_none_or(|v| !v.highlighted) {
            self.tour_then = (!then.is_empty()).then_some((abs, then));
            return opened;
        }
        Task::batch([opened, self.tour_show(then)])
    }

    /// Show what a step shows of the code, now that it is on screen.
    fn tour_show(&mut self, then: Vec<Message>) -> Task<Message> {
        Task::batch(then.into_iter().map(|msg| self.update(msg)))
    }

    /// The code's menu, opened at the caret as a right-click opens it
    /// there: no row of it has the keys, which are the tour's.
    fn on_tour_code_menu(&mut self) -> Task<Message> {
        let opened = self.open_context_menu_at_caret();
        let _ = self.end_ring(false);
        opened
    }

    /// The sample's function at the caret as commit `sha` left it: Time
    /// Travel, begun on it there.
    fn on_tour_past(&mut self, sha: String) -> Task<Message> {
        self.proj.time_travel_at = Some(sha);
        self.on_time_travel_start(true)
    }

    /// A file is on screen, its functions known: what the tour's step waits
    /// to show of it, if this is the file it waits for.
    pub(crate) fn tour_file_loaded(&mut self, abs: &Path) -> Task<Message> {
        match self.tour_then.take() {
            Some((at, then)) if at == abs => self.tour_show(then),
            other => {
                self.tour_then = other;
                Task::none()
            }
        }
    }
}

impl App {
    /// Handle a [`TutorialMsg`]: this feature's share of what `dispatch` routes
    /// (after its one ownership check and the menu bookkeeping).
    pub(crate) fn update_tutorial(&mut self, message: TutorialMsg) -> Task<Message> {
        match message {
            TutorialMsg::Start => self.on_tour_prepare(),
            TutorialMsg::SampleWritten(written) => self.on_sample_written(written),
            TutorialMsg::RetrySample => {
                let Some(prep) = self.tour_prep.as_mut() else {
                    return Task::none();
                };
                if !matches!(prep.sample, Some(Err(_))) {
                    return Task::none();
                }
                prep.sample = None;
                self.write_sample()
            }
            TutorialMsg::SetUp(page) => Task::done(Message::Settings(SettingsMsg::OpenAt(page))),
            TutorialMsg::SkipEmbeddings => {
                if let Some(prep) = self.tour_prep.as_mut() {
                    prep.skip_embeddings = true;
                }
                Task::none()
            }
            TutorialMsg::PrepClose => {
                self.tour_prep = None;
                Task::none()
            }
            TutorialMsg::Go => self.on_tour_go(),
            // Taken by the shell, which opens the window it begins in; one
            // that reaches a window anyway (none to open it) begins in it.
            TutorialMsg::InNewWindow(start) | TutorialMsg::BeginIn(start) => {
                self.begin_tour_in(start)
            }
            TutorialMsg::Begin => self.on_tutorial_start(),
            TutorialMsg::Step(delta) => self.on_tutorial_step(delta),
            TutorialMsg::GoTo(step) => self.on_tutorial_goto(step),
            TutorialMsg::CodeMenu if self.tutorial.is_some() => self.on_tour_code_menu(),
            TutorialMsg::Past(sha) if self.tutorial.is_some() => self.on_tour_past(sha),
            TutorialMsg::CodeMenu | TutorialMsg::Past(_) => Task::none(),
            TutorialMsg::Exit => self.on_tutorial_exit(),
        }
    }
}
