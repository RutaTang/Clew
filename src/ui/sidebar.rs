//! Left sidebar and its tabs (files/search/trail/notes/progress/semantic/walk;
//! the outline is `ui::outline`).

use super::*;
// Explicit macro imports shadow the glob from `super`, disambiguating
// iced's column!/row! from the prelude macros of the same name.
use iced::widget::{column, row};

/// The sidebar tabs in strip order — the one source of truth for both rendering
/// the strip and computing which one to scroll into view (`reveal_sidebar_tab`).
pub(crate) const SIDEBAR_TABS: [(&str, SidebarTab); 14] = [
    ("FILES", SidebarTab::Files),
    ("OUTLINE", SidebarTab::Outline),
    ("SEARCH", SidebarTab::Search),
    ("FIND", SidebarTab::Semantic),
    ("WALK", SidebarTab::Walk),
    ("NOTES", SidebarTab::Notes),
    ("TRAIL", SidebarTab::Trail),
    ("PROGRESS", SidebarTab::Progress),
    ("PROBLEMS", SidebarTab::Problems),
    ("HISTORY", SidebarTab::History),
    ("CALLS", SidebarTab::Calls),
    ("FLOW", SidebarTab::Flow),
    ("IMPORTS", SidebarTab::Imports),
    ("DOCS", SidebarTab::Docs),
];

/// How many of [`SIDEBAR_TABS`] stand on the strip itself: the reader's
/// everyday views, walkthroughs and their notes among them (where the
/// bookmarks were, which the notes took in). The rest open from what shows
/// them — a function's calls, tracing a value, the import graph, a symbol's
/// docs — from the overflow, the reader's progress first there, and from
/// the command palette; the strip's last button then wears the view's icon.
pub(crate) const STRIP_VIEWS: usize = 7;

/// Where the strip's views stand: their top edge below the top bar, and
/// their row's right edge (the ⋯'s) from the sidebar's left — what the
/// More views menu hangs from.
pub(crate) const VIEWS_ROW_TOP: f32 = 2.0;
pub(crate) const VIEWS_ROW_RIGHT_PAD: f32 = 10.0 + 2.0;
pub(crate) const VIEWS_ROW_H: f32 = 28.0 + 2.0 * 2.0;

/// A view's icon on its tab.
pub(crate) fn tab_glyph(tab: SidebarTab) -> Glyph {
    match tab {
        SidebarTab::Files => Glyph::Folder,
        SidebarTab::Outline => Glyph::Outline,
        SidebarTab::Search => Glyph::SearchCode,
        SidebarTab::Semantic => Glyph::FindMeaning,
        SidebarTab::Trail => Glyph::Route,
        SidebarTab::Calls => Glyph::Network,
        SidebarTab::Flow => Glyph::Flow,
        SidebarTab::Imports => Glyph::ImportGraph,
        SidebarTab::Walk => Glyph::Compass,
        SidebarTab::Notes => Glyph::Note,
        SidebarTab::Progress => Glyph::ListChecks,
        SidebarTab::Problems => Glyph::CircleX,
        SidebarTab::Docs => Glyph::Book,
        SidebarTab::History => Glyph::Branch,
        // A plugin's view wears the icon its plugin names (`shown_face`);
        // this is the plugins' own mark.
        SidebarTab::Plugin => Glyph::Plug,
    }
}

/// The command that opens a view, when one does: its shortcut is said in
/// the view's tooltip.
pub(crate) fn tab_action(tab: SidebarTab) -> Option<crate::keymap::Action> {
    match tab {
        SidebarTab::Search => Some(crate::keymap::Action::ProjectSearch),
        SidebarTab::Walk => Some(crate::keymap::Action::Walkthrough),
        _ => None,
    }
}

/// A view's name, as its tab's tooltip says it.
pub(crate) fn tab_name(tab: SidebarTab) -> &'static str {
    match tab {
        SidebarTab::Files => tr!("Files"),
        SidebarTab::Outline => tr!("Outline"),
        SidebarTab::Search => tr!("Search Text"),
        SidebarTab::Semantic => tr!("Semantic Search"),
        SidebarTab::Trail => tr!("Reading Trail"),
        SidebarTab::Calls => tr!("Call Hierarchy"),
        SidebarTab::Flow => tr!("Value Flow"),
        SidebarTab::Imports => tr!("Imports"),
        SidebarTab::Walk => tr!("Walkthroughs"),
        SidebarTab::Notes => tr!("Notes"),
        SidebarTab::Progress => tr!("Progress"),
        SidebarTab::Problems => tr!("Diagnosis"),
        SidebarTab::Docs => tr!("API Docs"),
        SidebarTab::History => tr!("History"),
        // A plugin's view is named by its plugin (`shown_face`).
        SidebarTab::Plugin => tr!("Plugins"),
    }
}

/// A plugin's view, while the sidebar shows one: its icon and its name, as
/// `plugin.toml` gives them.
pub(crate) fn plugin_face(app: &App) -> Option<(Glyph, String)> {
    let (_, view) = app.shown_side()?;
    Some((
        super::plugins::plugin_icon(view.icon()),
        crate::app::plugins::view_title(view),
    ))
}

/// What the strip's last button wears, and is named where the pointer
/// rests: the view showing, when it is one of its menu's — its icon and
/// its name, as the strip's own views have theirs — or, with none of them
/// showing, three dots and "More Views". The dots, raised, said only that
/// the view was one of the others.
pub(crate) fn more_views_face(showing: SidebarTab) -> (Glyph, &'static str) {
    let elsewhere = SIDEBAR_TABS
        .iter()
        .skip(STRIP_VIEWS)
        .any(|(_, tab)| *tab == showing);
    if elsewhere {
        (tab_glyph(showing), tab_name(showing))
    } else {
        (Glyph::More, tr!("More Views"))
    }
}

pub(crate) fn sidebar(app: &App) -> Element<'_, Message> {
    // The view's rows a list voice counts down: "open the third one".
    super::heard::list();
    // The views as a segmented row of icons, each naming itself on hover;
    // the chosen one raised as a chip.
    let segment =
        |glyph: Glyph, chosen: bool, name: &'static str, keys: Option<String>, msg: Message| {
            tip_at(
                button(
                    container(glyph::icon(
                        glyph,
                        if chosen {
                            theme::fg_bright()
                        } else {
                            theme::fg_muted()
                        },
                        15.0,
                    ))
                    .width(Fill)
                    .height(Fill)
                    .align_x(iced::Center)
                    .align_y(iced::Center),
                )
                .style(theme::segment(chosen))
                .padding(0)
                .width(Fill)
                .height(Length::Fixed(28.0))
                .on_press(super::heard::said(name, msg)),
                name,
                keys,
                tooltip::Position::Bottom,
            )
        };
    // A view not on the strip, opened by what shows it or from the ⋯: one
    // of Clew's own, or a plugin's.
    let elsewhere = app.sidebar == SidebarTab::Plugin
        || SIDEBAR_TABS
            .iter()
            .skip(STRIP_VIEWS)
            .any(|(_, t)| *t == app.sidebar);
    let mut tabs_row = Row::new().spacing(2);
    for (_, this) in SIDEBAR_TABS.iter().take(STRIP_VIEWS) {
        tabs_row = tabs_row.push(segment(
            tab_glyph(*this),
            app.sidebar == *this,
            tab_name(*this),
            tab_action(*this).map(|action| app.keymap.chord(action).caps()),
            Message::Window(WindowMsg::SidebarTabPicked(*this)),
        ));
    }
    // The views not on the strip, from a menu: raised while one of them
    // shows, or the menu is open.
    let (more_glyph, more_name) = plugin_face(app).unwrap_or_else(|| {
        let (glyph, name) = more_views_face(app.sidebar);
        (glyph, name.to_string())
    });
    let more = tip_at(
        button(
            container(glyph::icon(
                more_glyph,
                if elsewhere || app.show_views_menu {
                    theme::fg_bright()
                } else {
                    theme::fg_muted()
                },
                15.0,
            ))
            .width(Fill)
            .height(Fill)
            .align_x(iced::Center)
            .align_y(iced::Center),
        )
        .style(theme::segment(elsewhere || app.show_views_menu))
        .padding(0)
        // As wide as each view beside it: narrower, its dots stood off the
        // views' even pitch, nearer the trough's edge than the first view.
        .width(Fill)
        .height(Length::Fixed(28.0))
        .on_press(super::heard::said(
            tr!("More Views"),
            Message::Window(WindowMsg::ToggleViewsMenu),
        )),
        more_name,
        None,
        tooltip::Position::Bottom,
    );
    let tabs = container(tabs_row.push(more))
        .padding(2)
        .style(theme::trough);
    // A view not on the strip has no name over it: the strip's last button
    // wears its icon, and says its name where the pointer rests, as the
    // strip's own views are told apart. Each begins with what acts on its
    // list — a search, a switch, what its tree is of — as they do; its name
    // stood over that, a heading where the view begins.

    // The Files view's search: what is typed takes the tree's place with
    // the files and folders it finds, best first — a search, and marked as
    // one: named a filter under a funnel, it read as narrowing the tree it
    // replaces. Escape in the field, or its ×, empties it: it stayed filled
    // however often Escape was pressed, and only deleting every letter
    // brought the tree back.
    let filter: Element<'_, Message> =
        if app.sidebar == SidebarTab::Files && app.proj.project.is_some() {
            search_field(
                tr!("Search Files"),
                &app.file_filter,
                Some(super::file_filter_id()),
                |s| Message::Window(WindowMsg::FileFilterChanged(s)),
                Some(Message::Window(WindowMsg::FileFilterSubmitted)),
                Message::Window(WindowMsg::FileFilterEscaped),
                // ↓ goes down to the tree under it — when it shows a row.
                tree_has_rows(app).then_some(Message::Window(WindowMsg::FileFilterDown)),
            )
        } else {
            slot()
        };

    let content: Element<'_, Message> = match app.sidebar {
        SidebarTab::Files => files_tab(app),
        SidebarTab::Outline => super::outline::outline_tab(app),
        SidebarTab::Search => search_tab(app),
        SidebarTab::Semantic => semantic_tab(app),
        SidebarTab::Trail => trail_tab(app),
        SidebarTab::Calls => calls_tab(app),
        SidebarTab::Flow => flow_tab(app),
        SidebarTab::Imports => imports_tab(app),
        SidebarTab::Walk => walk_tab(app),
        SidebarTab::Notes => notes_tab(app),
        SidebarTab::Progress => progress_tab(app),
        SidebarTab::Problems => super::problems::problems_tab(app),
        SidebarTab::Docs => docs_tab(app),
        SidebarTab::History => super::history::history_tab(app),
        SidebarTab::Plugin => super::plugins::plugin_side(app),
    };

    // Each tab's own widgets: tabs of one shape (a list in a scrollable)
    // were handed each other's scroll offset as one replaced another —
    // and one plugin's view another's, which are one tab.
    container(column![
        container(tabs).padding(Padding {
            top: 2.0,
            right: 10.0,
            bottom: SIDEBAR_GAP,
            left: 10.0,
        }),
        filter,
        crate::ui::fresh::fresh_for(
            &(
                app.sidebar,
                (app.sidebar == SidebarTab::Plugin).then_some(&app.side_plugin)
            ),
            content
        )
    ])
    .width(Length::Fixed(app.sidebar_width))
    .height(Fill)
    .style(theme::chrome)
    .into()
}

/// The guided-walkthrough tab. The top bar toggles between *searching* the saved
/// library of tours and *walking* (generating) a new one. Opening a tour steps
/// through it, each step driving the editor to its anchor; regenerating a tour
/// lives next to its title.
pub(crate) fn walk_tab(app: &App) -> Element<'_, Message> {
    let header = walk_header(app);
    // Nothing stands over the tours to write another: "Where to start
    // reading", "Review Changes" and, after a debug run, "Walk the last
    // run" did — tours yet to be written, set over the ones there are.
    // A run is walked from its own panel's head (`panels::trace_control`,
    // "Walk This Run"), which the last of them said again here.

    // The library list is always shown under the input; selecting a tour expands
    // its steps inline (accordion) and its narration into the bottom pane — no
    // separate "back to library" navigation. Generation is shown per-row, so the
    // rest of the library stays usable while a tour is being built.
    // Nor is there a pane for it while the step is read in the bottom
    // panel (`App::walk_in_panel`): the tour's steps have the sidebar.
    let Some(wt) = app.proj.walk.open_tour().filter(|_| !app.walk_in_panel()) else {
        return column![header, hairline(), walk_library(app)]
            .height(Fill)
            .into();
    };

    // The divider says where the pointer is in the window; the narration
    // is inside its frame. The narration as tall as the room leaves the
    // list its steps (`narration_room`).
    let frame = app.window_frame;
    let set = app.walk_ui.narration_height;
    // Built only when laid out, which a gathering of what voice can press
    // never does: built once more for it, here, so the tours' rows and the
    // narration's buttons are said as clicked.
    if super::heard::gathering() {
        drop(walk_library(app));
        drop(walk_narration(app, wt, app.sidebar_width, NARRATION_TALL));
    }
    let lower = iced::widget::responsive(move |room| {
        column![
            walk_library(app),
            crate::resize::Divider::horizontal(move |v| {
                Message::Walk(WalkMsg::ResizeNarration(v - frame))
            }),
            walk_narration(app, wt, room.width, narration_room(set, room.height)),
        ]
        .height(Fill)
        .into()
    });
    column![header, hairline(), lower].height(Fill).into()
}

/// The most the open tour's narration takes until the reader sets it.
const NARRATION_TALL: f32 = 240.0;
/// The least it takes: its nav row and a line or two of its words.
const NARRATION_SHORT: f32 = 90.0;
/// The least the tours' list keeps above it: the open tour's row and a
/// step or two under it.
const STEPS_ROOM: f32 = 150.0;

/// How tall the open tour's narration is, of `room` it shares with the
/// list of tours above it: the height the reader `set` by the divider, or
/// two fifths of the room up to [`NARRATION_TALL`] — each short of the
/// list's [`STEPS_ROOM`]. 240 tall in any window, it left a short one's
/// list (French, 1100×700) a tour's title, why it has fewer steps than
/// stops, and half a step, over a narration of three lines and blank.
pub(crate) fn narration_room(set: Option<f32>, room: f32) -> f32 {
    let most = (room - STEPS_ROOM).max(NARRATION_SHORT);
    set.unwrap_or_else(|| (room * 0.4).clamp(NARRATION_SHORT, NARRATION_TALL))
        .min(most)
}

/// A tour's title as shown: a run's plain one ("Run: main.py", kept in
/// English as made) said in the language spoken now — it stayed English
/// beside French words — and as what it is, a debug run: "Run: main.py"
/// over "Debug run (main.py)" said it two ways.
pub(crate) fn walk_title(wt: &crate::walkthrough::Walkthrough) -> String {
    match plain_run_of(wt) {
        Some(program) => tr!("Debug Run of {program}", program = program),
        None => wt.title.clone(),
    }
}

/// Why a run's tour has fewer steps than the run had stops, when it has:
/// steps through one function make one step, and a stop outside the
/// project makes none. `None` for any other tour, and for a run's whose
/// every stop is a step.
pub(crate) fn folded_stops(wt: &crate::walkthrough::Walkthrough) -> Option<String> {
    // How many the run made: as kept with its steps, else (a tour saved
    // before it was) at least the last one it kept — stops left out at
    // the end, outside the project, went uncounted.
    let stops = wt
        .steps
        .iter()
        .filter_map(|s| s.stop.as_ref().map(|f| f.ordinal.max(f.of)))
        .max()?;
    let steps = wt.steps.len();
    (stops > steps).then(|| {
        trn!(
            "1 step from {stops} stops. A function stepped through counts as one step, and stops outside the project are left out.",
            "{n} steps from {stops} stops. A function stepped through counts as one step, and stops outside the project are left out.",
            steps,
            stops = stops
        )
    })
}

/// The program a run's tour made without a model is of: its title, as
/// shown, already names it.
fn plain_run_of(wt: &crate::walkthrough::Walkthrough) -> Option<&str> {
    wt.scope
        .strip_prefix("@trace ")
        .filter(|program| wt.title == crate::walkthrough::plain_run_title(program))
}

/// A step's title as shown: a run's step made without a model named by its
/// stop as well — "Stop 3: discounts", counted as the debug panel counts
/// them — in the language spoken now. A breakpoint hit fourteen times in
/// one function listed fourteen "discounts", and nothing told them apart.
pub(crate) fn step_title(step: &crate::walkthrough::Step) -> String {
    match &step.stop {
        Some(facts) if step.symbol.as_deref() == Some(step.title.as_str()) => {
            tr!("Stop {n}: {name}", n = facts.ordinal, name = step.title)
        }
        _ => step.title.clone(),
    }
}

/// What a tour's row says under its title: its scope, and when a run's
/// tour was made — "Debug run (main.py), 5 min ago", or "5 min ago" alone
/// under "Debug run of main.py" — as every run of one program is named
/// alike.
pub(crate) fn walk_subtitle(wt: &crate::walkthrough::Walkthrough) -> String {
    let scope = scope_label(&wt.scope);
    let when = wt
        .made
        .map(|made| crate::app::ask_sessions::when(made, crate::app::ask_sessions::now()));
    match when {
        // Its title says what it is: under it, when ("5 min ago").
        Some(when) if plain_run_of(wt).is_some() => when,
        Some(when) => tr!("{what}, {when}", what = scope, when = when),
        None => scope,
    }
}

/// Where a tour was left, of its stops — "3/12", as its narration counts
/// them — once it was walked on (`Walkthrough::walked_on`): one opened
/// and left at its first stop is taken up where any tour starts, and says
/// nothing of it.
pub(crate) fn walk_left(wt: &crate::walkthrough::Walkthrough) -> Option<String> {
    let n = wt.steps.len();
    wt.walked
        .as_ref()
        .filter(|walked| walked.at < n && wt.walked_on())
        .map(|walked| super::chrome::nth_of(walked.at + 1, n))
}

/// A human label for a walkthrough's scope: the whole codebase, a change review,
/// a debug run, or the user's feature prompt — each named as the action
/// that makes it is, in the language spoken now.
pub(crate) fn scope_label(scope: &str) -> String {
    if scope.is_empty() {
        tr!("Whole Codebase").to_string()
    } else if scope == crate::walkthrough::GUIDE_SCOPE {
        tr!("Where to Start Reading").to_string()
    } else if crate::overview::is_overview_scope(scope) {
        // One of the overview's: said so, as the page that wrote it is
        // named. Its row said the key it is kept under, "@overview/main".
        tr!("Overview").to_string()
    } else if let Some(rest) = scope.strip_prefix("@trace") {
        match rest.trim() {
            "" => tr!("Debug Run").to_string(),
            program => tr!("Debug Run ({program})", program = program),
        }
    } else if let Some(rest) = scope.strip_prefix("@diff") {
        match rest.trim() {
            // The review on its way, before its branch is known: titled
            // "Change review (changes)", it said "changes" twice.
            // Named as the button that makes it: "Change review" under
            // "Review Changes" read as another thing.
            _ if scope == crate::app::DIFF_SCOPE_PENDING => tr!("Review Changes").to_string(),
            "" => tr!("Review Changes").to_string(),
            // What it was against, as git's side wrote it in English:
            // said in the language spoken now.
            "last commit" => tr!("Review Changes (Last Commit)").to_string(),
            label => match label.strip_prefix("vs ") {
                Some(base) => tr!("Review Changes (vs {base})", base = base),
                None => tr!("Review Changes ({label})", label = label),
            },
        }
    } else {
        scope.to_string()
    }
}

/// The top bar: a Search/Walk segmented toggle, the shared input, and (in Walk
/// mode) a Generate button.
pub(crate) fn walk_header(app: &App) -> Element<'_, Message> {
    // With no tour yet there is nothing to search: the tab opens on New,
    // where it opened on an empty "Search walkthroughs…" field.
    let empty = app.proj.walk.library.is_empty();
    let is_search = app.walk_ui.mode == crate::WalkMode::Search && !empty;
    // Two segments, the mode in use raised; only the other is pressable (it
    // flips mode). On a line of its own — beside the field it left the field
    // too narrow to say what it is for — and across it, in halves: two
    // small chips at its start sat cramped against its edge with the line's
    // room empty beside them. Drawn as every switch of the sidebar is
    // (`form::segmented_across`): built by hand, it stood taller than
    // they do, its words a size larger.
    let flip = |label: &str| {
        // With no tour, Search has nothing to search: pressed, it does
        // nothing (the header shows New until the first tour lands).
        if empty && label == tr!("Search") {
            Message::Noop
        } else {
            Message::Walk(WalkMsg::ToggleMode)
        }
    };
    let toggle = super::form::segmented_across([
        (tr!("Search").to_string(), is_search, flip(tr!("Search"))),
        (tr!("New").to_string(), !is_search, flip(tr!("New"))),
    ]);

    // Short enough to be read whole beside Generate: "A feature (optional)"
    // was cut at "(optiona". Generate's tip says an empty field tours the
    // whole codebase.
    let placeholder = if is_search {
        tr!("Search Walkthroughs")
    } else {
        tr!("A Feature")
    };
    let mut input = text_input(placeholder, &app.walk_ui.input)
        .on_input(|v| Message::Walk(WalkMsg::InputChanged(v)));
    if !is_search {
        // Enter submits the same way the Generate button does ("" = whole codebase).
        input = input.on_submit(Message::Walk(WalkMsg::Generate(app.walk_ui.input.clone())));
    }
    let mut field = row![side_field(input, &app.walk_ui.input)]
        .spacing(6)
        .align_y(iced::Center);
    if !is_search {
        // It writes with the model: marked so, and said so where the
        // pointer rests — Enter in the field does the same. As tall as the
        // field it stands beside, its words centred on the field's: it
        // stood 6 shorter, its top and foot off the field's.
        field = field.push(super::toolbar::tip_at(
            button(
                container(super::toolbar::ai_words(
                    tr!("Generate"),
                    ts::BODY,
                    theme::fg(),
                ))
                .height(Fill)
                .align_y(iced::Center),
            )
            .style(theme::secondary_button)
            .height(Length::Fixed(FILTER_H))
            .padding([0, 10])
            .on_press(super::heard::said(
                tr!("Generate"),
                Message::Walk(WalkMsg::Generate(app.walk_ui.input.clone())),
            )),
            tr!("The AI writes a tour of this feature, or of the whole codebase (one AI call)"),
            None,
            iced::widget::tooltip::Position::Bottom,
        ));
    }
    // At the sidebar's line for boxes, just under the views' switch, as
    // the Files view's filter is: 8 in all round set it 2 wider than the
    // switch above it and 8 lower than the filter.
    container(column![toggle, field].spacing(8))
        .padding(Padding {
            top: 0.0,
            right: SIDE_PAD,
            bottom: 8.0,
            left: SIDE_PAD,
        })
        .into()
}

/// The library list: every saved tour, filtered by the search query, each with a
/// per-tour Regenerate button on the right.
pub(crate) fn walk_library(app: &App) -> Element<'_, Message> {
    let query = if app.walk_ui.mode == crate::WalkMode::Search {
        app.walk_ui.input.trim().to_lowercase()
    } else {
        String::new()
    };
    let matches = |wt: &crate::walkthrough::Walkthrough| {
        query.is_empty()
            || walk_title(wt).to_lowercase().contains(&query)
            // By what its row says under its title, not the key it is
            // kept under: "main" found every overview's main tour.
            || scope_label(&wt.scope).to_lowercase().contains(&query)
    };

    let visible: Vec<(usize, &crate::walkthrough::Walkthrough)> = app
        .proj
        .walk
        .library
        .iter()
        .enumerate()
        .filter(|(_, wt)| matches(wt))
        .collect();

    // The scope currently generating, and — if no row below shows it (a
    // brand-new scope, or one a search hides) — a temporary "pending" row at
    // the top, so what is being made, and its Stop, are always in sight.
    let gen_scope = app.proj.walk.generating.as_deref();
    let pending_new: Option<&str> =
        gen_scope.filter(|s| !visible.iter().any(|(_, w)| w.scope.as_str() == *s));

    // A generation that failed, for a scope with no tour yet: its row stays,
    // saying why, with a way to try again.
    let failed = app
        .proj
        .walk
        .failed
        .as_ref()
        .filter(|_| gen_scope.is_none());
    let failed_new = failed.filter(|(scope, _)| {
        !app.proj
            .walk
            .library
            .iter()
            .any(|w| w.scope.as_str() == scope.as_str())
    });

    if app.proj.walk.library.is_empty() && pending_new.is_none() && failed_new.is_none() {
        return empty_state(Glyph::Compass, tr!("No Walkthroughs"), "", None);
    }
    if visible.is_empty() && pending_new.is_none() && failed_new.is_none() {
        return empty_state(Glyph::Search, tr!("No Matches"), "", None);
    }

    // The current step of the open tour (for highlighting the expanded steps).
    let cur = app
        .proj
        .walk
        .open_tour()
        .map(|w| app.proj.walk.step.min(w.steps.len().saturating_sub(1)));

    // In from the view's edges as its fields and the other views' rows are.
    let mut list = Column::new().spacing(2).padding(Padding {
        top: 8.0,
        right: SIDE_PAD,
        bottom: 8.0,
        left: SIDE_PAD,
    });

    // A new tour being generated shows a pending row until it lands in the library.
    // Stoppable as a regenerated row is: a first tour, a change review and a
    // first narration are made here, and had no control at all.
    if let Some(scope) = pending_new {
        let label = scope_label(scope);
        // Said "Stop: …" by what it stops, as each row's are.
        let stop = super::chrome::remove_button(
            tr!("Stop Generating It"),
            super::heard::said_to(tr!("Stop"), &label, Message::Walk(WalkMsg::Cancel)),
        );
        // Being made: Regenerate's own mark turning where a tour's
        // stands, and no words under its name ("Generating…" stood
        // there). As tall as the row it becomes, name and line under it.
        list = list.push(
            container(
                row![
                    text(label).size(ts::BODY).color(theme::fg()).width(Fill),
                    super::chrome::beside_remove_at_work(Glyph::Refresh),
                    stop,
                ]
                .spacing(2)
                .height(ts::BODY * 1.3 + 1.0 + ts::CAPTION * 1.3)
                .align_y(iced::Center),
            )
            .width(Fill)
            // Its × where the tours' own are.
            .padding(Padding {
                top: 6.0,
                right: WALK_CONTROLS_PAD,
                bottom: 6.0,
                left: 8.0,
            }),
        );
    }

    if let Some((scope, why)) = failed_new {
        let label = scope_label(scope);
        // The ways on from it as the status line's failure offers its own.
        let retry = super::statusbar::failure_link(
            tr!("Try Again"),
            super::heard::said_to(
                tr!("Try Again"),
                &label,
                Message::Walk(WalkMsg::again(scope)),
            ),
        );
        let forget = super::chrome::remove_button(
            tr!("Dismiss"),
            super::heard::said_to(
                tr!("Dismiss"),
                &label,
                Message::Walk(WalkMsg::ForgetFailure),
            ),
        );
        // Where it points at a setting (the base URL, the key), the way
        // there: beside Try again and as it is, not plain words on a line
        // of their own.
        let settings = crate::app::tasks::setting_to_fix(why).map(|field| {
            super::statusbar::failure_link(
                tr!("Settings"),
                super::heard::said(
                    tr!("Settings"),
                    Message::Settings(crate::SettingsMsg::Fix(field)),
                ),
            )
        });
        // Its title across the row, with only its × beside it; why it
        // failed under that, and the ways forward under that, as Time
        // Travel's failed band has them. Beside Try again and Settings the
        // title was squeezed to a word a line ("Review / changes / (last /
        // commit)"), "checkout" cut to "checkou" in French; and beside
        // them the reason was a column a word or two wide, five lines tall.
        let body = column![
            row![
                text(label)
                    .size(ts::BODY)
                    .color(theme::fg())
                    .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
                    .width(Fill),
                forget,
            ]
            .spacing(2)
            .align_y(iced::Center),
            // Kept as it failed, said in the language spoken now.
            text(tr!(
                "Failed: {reason}",
                reason = crate::app::tasks::ai_reason(why)
            ))
            .size(ts::CAPTION)
            .color(theme::danger())
            .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
            .width(Fill),
            row![retry]
                .extend(settings)
                .spacing(2)
                .align_y(iced::Center),
        ]
        .spacing(2);
        list = list.push(container(body).width(Fill).padding(Padding {
            top: 6.0,
            right: WALK_CONTROLS_PAD,
            bottom: 6.0,
            left: 8.0,
        }));
    }

    for (_, wt) in visible {
        let is_open = app.proj.walk.open.as_deref() == Some(wt.scope.as_str());
        let busy = gen_scope == Some(wt.scope.as_str());
        // Its regeneration failed: said under its title until it is asked
        // for again (the tour it had is kept).
        let failed_here = failed
            .filter(|(scope, _)| scope.as_str() == wt.scope.as_str())
            .map(|(_, why)| why);
        // Made again, it says what it said: its Regenerate turns beside
        // it. ("Generating…" stood under its title, in the accent.)
        let (subtitle, sub_color) = if let Some(why) = failed_here.filter(|_| !busy) {
            (
                tr!(
                    "Couldn't regenerate it: {reason}",
                    reason = crate::app::tasks::ai_reason(why)
                ),
                theme::danger(),
            )
        } else {
            // Where it was left, after what it is of: it is taken up
            // there. Not on the one open, whose count beside its ‹ and ›
            // says where it is.
            let said = walk_subtitle(wt);
            let said = match walk_left(wt).filter(|_| !is_open) {
                Some(place) => tr!("{what}, {when}", what = said, when = place),
                None => said,
            };
            (said, theme::dim())
        };
        // The tour row: a full-width clickable title (so its selected highlight
        // spans the whole row) with the regenerate/delete controls layered on top
        // at the right via a stack. Leave right padding for them so the title
        // text never runs under the controls.
        let title = button(
            column![
                text(walk_title(wt)).size(ts::BODY).color(if is_open {
                    theme::fg_bright()
                } else {
                    theme::fg()
                }),
                text(subtitle).size(ts::CAPTION).color(sub_color),
            ]
            .spacing(1),
        )
        .style(theme::list_row(is_open))
        .width(Fill)
        .padding(Padding {
            top: 6.0,
            right: WALK_CONTROLS_PAD + 2.0 * REMOVE_SIDE + 2.0 + 8.0,
            bottom: 6.0,
            left: 8.0,
        })
        .on_press(super::heard::row(
            || walk_title(wt),
            if is_open {
                Message::Walk(WalkMsg::Back)
            } else {
                Message::Walk(WalkMsg::Open(wt.scope.clone()))
            },
        ));
        // Each control says what it does where the pointer rests: ↻ (paid)
        // and × (gone for good) looked alike, and said nothing. Each is
        // said by the tour it is done to ("Delete: …"), as well as by its
        // tip.
        let controls: Element<'_, Message> = if busy {
            // Stoppable while it is made: the row had no control at all.
            // Regenerate's mark turns where it stands at rest.
            row![
                super::chrome::beside_remove_at_work(Glyph::Refresh),
                super::chrome::remove_button(
                    tr!("Stop Generating It"),
                    super::heard::said_to_with(
                        tr!("Stop"),
                        || walk_title(wt),
                        Message::Walk(WalkMsg::Cancel),
                    ),
                ),
            ]
            .spacing(2)
            .into()
        } else {
            // A debug run's tour is made again only from the run it records.
            let again = app.can_regenerate(&wt.scope);
            let regenerate = super::chrome::beside_remove(
                Glyph::Refresh,
                if !again {
                    tr!(
                        "This walkthrough records a debug run. Debug the program again to record a new one"
                    )
                } else if wt.scope.starts_with("@trace ") {
                    // It takes the last run of the program, which may
                    // not be the one this tour records: said, as it
                    // replaces this one.
                    tr!("Replace with the last run, narrated with AI (one AI call)")
                } else {
                    tr!("Regenerate with AI (One AI Call)")
                },
                again.then(|| {
                    super::heard::said_to_with(
                        tr!("Regenerate"),
                        || walk_title(wt),
                        Message::Walk(WalkMsg::Regenerate(wt.scope.clone())),
                    )
                }),
            );
            row![
                regenerate,
                super::chrome::remove_button(
                    tr!("Delete This Walkthrough"),
                    super::heard::said_to_with(
                        tr!("Delete"),
                        || walk_title(wt),
                        Message::Walk(WalkMsg::Delete(wt.scope.clone())),
                    ),
                ),
            ]
            .spacing(2)
            .into()
        };
        let tour_row: Element<'_, Message> = {
            let controls = container(controls)
                .width(Fill)
                .height(Fill)
                .align_x(iced::Right)
                .align_y(iced::Center)
                .padding(Padding {
                    top: 0.0,
                    right: WALK_CONTROLS_PAD,
                    bottom: 0.0,
                    left: 0.0,
                });
            stack![title, controls].into()
        };
        list = list.push(tour_row);

        // Expanded: the tour's steps, indented, current one highlighted.
        if is_open {
            // A run's tour has fewer steps than the run had stops: said
            // why, above them — "Stop 1" then "Stop 4" said nothing of 2
            // and 3, of a run that stopped four times.
            if let Some(why) = folded_stops(wt) {
                list = list.push(
                    container(
                        text(why)
                            .size(ts::CAPTION)
                            .color(theme::dim())
                            .wrapping(iced::widget::text::Wrapping::Word),
                    )
                    .padding(Padding {
                        top: 2.0,
                        right: 8.0,
                        bottom: 4.0,
                        left: 22.0,
                    }),
                );
            }
            // Its stops as the graph they are (`walkgraph`): a path one
            // rail of dots, a reading guide its tree, one that forks each
            // way in its lane — the stop being walked lit, those walked
            // filled. A path's were rows numbered 1, 2, 3 (a tick where
            // one was walked) and a guide's a list of marks, beside the
            // dots of one that forks: three looks for one thing. As wide
            // as the tour's own row over it, so the stop being walked is
            // lit to the edge its tour's row is.
            list = list.push(
                container(super::walkgraph::walk_graph(wt, cur)).padding(iced::padding::bottom(4)),
            );
        }
    }

    scrollable(list.width(Fill))
        .direction(thin_scroll())
        .style(theme::overlay_scrollbar)
        .height(Fill)
        .into()
}

/// How far a walkthrough row's controls stand in from its right edge.
const WALK_CONTROLS_PAD: f32 = 6.0;

/// The gap between the walk's nav row's controls: each an icon in a
/// square with air round it. As far apart as the row's file is from them
/// (6), the five took the file's room — in a sidebar as wide as it opens,
/// "teashop/delta.py" was cut to its last letters.
const NAV_GAP: f32 = 2.0;

/// The room the walk's nav row keeps besides its file and its count: its
/// padding, the Start over, ‹, ›, Expand and × buttons, the gap after the
/// file and the gaps between the controls.
const NAV_FIXED_W: f32 = 16.0 + 5.0 * super::chrome::REMOVE_SIDE + 6.0 + 5.0 * NAV_GAP + 6.0;

/// How far in from the pane's left edge the narration's words stand.
const NARRATION_EDGE: f32 = 8.0;

/// The bottom pane for the open tour, `width` wide: a compact nav row
/// (file + step counter + prev/next) over the current step's rendered
/// narration.
pub(crate) fn walk_narration<'a>(
    app: &'a App,
    wt: &'a crate::walkthrough::Walkthrough,
    width: f32,
    height: f32,
) -> Element<'a, Message> {
    let n = wt.steps.len();
    let cur = app.proj.walk.step.min(n.saturating_sub(1));
    let Some(step) = wt.steps.get(cur) else {
        return space().into();
    };

    // The file cut from its start to the room the buttons leave it, its
    // name kept: whole, a long path pushed the next step's › out of the
    // pane.
    let count_w =
        super::steady::width_of(&super::chrome::nth_of(n, n), ts::SMALL, crate::fonts::UI);
    let room = width - NAV_FIXED_W - count_w;
    let file = step_file(
        app,
        super::steady::elide_start(&step.file, ts::CAPTION, crate::fonts::UI, room.max(0.0)),
        iced::widget::text::Wrapping::None,
    );
    let controls = row![
        // What was walked of the tour, cleared: back at its first stop,
        // no other ticked (`WalkMsg::ClearRecord`). With the steps it
        // goes back over, as a fake run's Start over is; faded on a tour
        // still at its first stop with no other walked.
        // (As large as the row's ×, as Expand before it is: at a row
        // icon's own size it stood a quarter larger.)
        super::chrome::beside_remove(
            Glyph::Restart,
            tr!("Start Over"),
            wt.walked_on()
                .then(|| Message::Walk(WalkMsg::ClearRecord(wt.scope.clone()))),
        ),
        // Named where the pointer rests, and nothing to press at either
        // end: at "1/1" both stayed lit, and did nothing. Drawn as the
        // chevrons they are, in the square of a row's other icons: typed
        // as "‹" and "›" they stood a size over the words beside them.
        super::chrome::row_action(
            Glyph::ChevronLeft,
            tr!("Previous Step"),
            (cur > 0).then_some(Message::Walk(WalkMsg::Step(-1))),
        ),
        // As wide as it reads at the last step: the ‹ before it moved as
        // the count gained a digit, under the pointer stepping through.
        {
            let said = super::chrome::nth_of(cur + 1, n);
            super::steady::slot(
                super::chrome::level_text(said.clone(), ts::SMALL).color(theme::dim()),
                &said,
                &[&super::chrome::nth_of(n, n)],
                ts::SMALL,
            )
        },
        super::chrome::row_action(
            Glyph::ChevronRight,
            tr!("Next Step"),
            (cur + 1 < n).then_some(Message::Walk(WalkMsg::Step(1))),
        ),
        // The step read in the bottom panel, under the code and as wide
        // as it (`PanelKind::Walk`): in a pane as narrow as the sidebar a
        // figure is too small to read, and a long step a few words a
        // line. Not in a dialog over the window, which hid the code the
        // step is about.
        super::chrome::beside_remove(
            Glyph::Expand,
            tr!("Expand"),
            app.walk_panel_able().then(|| {
                Message::Window(WindowMsg::ShowPanel(crate::app::state::PanelKind::Walk))
            }),
        ),
        // The tour put away, back to the list of them: only a second
        // click on its row in the list did that.
        super::chrome::remove_button(tr!("Close"), Message::Walk(WalkMsg::Back)),
    ]
    .spacing(NAV_GAP)
    .align_y(iced::Center);
    let nav = row![container(file).width(Fill), controls]
        .spacing(6)
        .align_y(iced::Center)
        .padding([4, 8]);

    // Before it is laid out (`prepared`), its words as they are, in the
    // size and lines they come in (`render_prepared`'s), fainter. A figure
    // as wide as the pane's words run, its height following: held to the
    // width it was drawn for, it stood small between two blank bands.
    let inner = (width - NARRATION_EDGE - super::chrome::BAR_GUTTER).max(1.0);
    let body: Element<'_, Message> = if app.proj.walk.prepared.is_empty() {
        text(step.said().into_owned())
            .size(theme::PROSE_SIZE)
            .color(theme::dim())
            .width(Fill)
            .into()
    } else {
        Column::with_children(render_prepared_in(app, &app.proj.walk.prepared, inner))
            .spacing(8)
            .width(Fill)
            .into()
    };
    // From its top for each step and tour (`fresh`), not where the last
    // step's narration was scrolled to. Where the tour goes on from here
    // comes after what the stop says, as it is read: over it, the ways
    // on stood before the words that say what they are ways on from.
    let narration = crate::ui::fresh::fresh_for(
        &(&wt.title, &wt.scope, cur),
        scrollable(column![
            container(body).padding(Padding {
                top: 0.0,
                right: super::chrome::BAR_GUTTER,
                bottom: 8.0,
                left: NARRATION_EDGE,
            }),
            ways(app, wt, cur, NARRATION_EDGE, super::chrome::BAR_GUTTER),
        ])
        .direction(thin_scroll())
        .style(theme::overlay_scrollbar)
        .height(Fill),
    );

    container(column![nav, narration])
        .height(Length::Fixed(height))
        .into()
}

/// A step's file, as `shown`: in the accent — or, where the step did not
/// land where it meant to (its file is not in the project, its symbol is
/// not in the file: `WalkState::anchor_note`), in the warning's colour,
/// with why where the pointer rests on it.
///
/// Why stood as a sentence in that colour over the narration, two lines
/// of a pane a few lines tall, saying again what the status line says as
/// the step is opened.
pub(crate) fn step_file<'a>(
    app: &'a App,
    shown: String,
    wrapping: iced::widget::text::Wrapping,
) -> Element<'a, Message> {
    let lost = app.proj.walk.anchor_note.as_deref();
    let file = text(shown)
        .size(ts::CAPTION)
        .color(if lost.is_some() {
            theme::warning()
        } else {
            theme::accent()
        })
        .wrapping(wrapping);
    match lost {
        Some(why) => super::toolbar::tip_at(
            file,
            why.to_string(),
            None,
            iced::widget::tooltip::Position::Bottom,
        ),
        None => file.into(),
    }
}

/// How far in from the bottom panel's edges a step's words stand: under
/// its head's title.
const PANEL_EDGE: f32 = 18.0;

/// The step being walked, read in the bottom panel (`PanelKind::Walk`):
/// under the code it is about, which stays in sight over it, and as wide
/// as the panel — a figure as wide as it was drawn, up to that. What the
/// panel's head says of it, and its ‹ and ›, are the head's
/// (`panels::bottom_panel`).
pub(crate) fn walk_panel<'a>(
    app: &'a App,
    wt: &'a crate::walkthrough::Walkthrough,
) -> Element<'a, Message> {
    // Built only when laid out, which a gathering of what voice can press
    // never does: built once more for it, here ([`walk_tab`]).
    if super::heard::gathering() {
        drop(walk_panel_page(app, wt, app.window_width));
    }
    iced::widget::responsive(move |room| walk_panel_page(app, wt, room.width)).into()
}

/// [`walk_panel`]'s page, `width` wide.
fn walk_panel_page<'a>(
    app: &'a App,
    wt: &'a crate::walkthrough::Walkthrough,
    width: f32,
) -> Element<'a, Message> {
    let cur = app.proj.walk.step.min(wt.steps.len().saturating_sub(1));
    let Some(step) = wt.steps.get(cur) else {
        return space().into();
    };
    let inner = (width - 2.0 * PANEL_EDGE).max(1.0);
    // As a page of Clew's own prose is read (`render_page`): the lines
    // run the panel's width, and are set apart for it.
    let body: Element<'_, Message> = if app.proj.walk.prepared.is_empty() {
        text(step.said().into_owned())
            .size(theme::PROSE_SIZE)
            .line_height(1.6)
            .color(theme::dim())
            .width(Fill)
            .into()
    } else {
        Column::with_children(render_page_in(app, &app.proj.walk.prepared, inner))
            .spacing(10)
            .width(Fill)
            .into()
    };
    // From its top for each step, and apart from where the sidebar's pane
    // was scrolled to.
    crate::ui::fresh::fresh_for(
        &(&wt.title, &wt.scope, cur, "panel"),
        scrollable(
            column![
                container(body).padding(Padding {
                    top: 12.0,
                    right: PANEL_EDGE,
                    bottom: 12.0,
                    left: PANEL_EDGE,
                }),
                ways(app, wt, cur, PANEL_EDGE, PANEL_EDGE),
            ]
            .width(Fill),
        )
        .direction(thin_scroll())
        .style(theme::overlay_scrollbar)
        .width(Fill)
        .height(Fill),
    )
}

/// How far a way's row is padded each side: its wash runs that far past
/// its words, which stand on the edge of the words over them.
const WAY_PAD: f32 = 6.0;

/// Where a walkthrough that forks goes on from the stop being walked,
/// under what the stop says: each way a row — the stop it leads to and,
/// under that, when it is taken — lit and pressed as a whole; and, where
/// ways join, the stops it is also reached from that the reader has not
/// walked. Its words `near` in from the left and `far` from the right, as
/// the words over it are. Nothing for a tour that is a path.
///
/// They were a line of bordered pills after a small "Next:", each as wide
/// as its words: with a condition in it a pill ran the pane's width, and
/// the two stood stacked like a form's buttons, over the words they are
/// ways on from.
fn ways<'a>(
    app: &'a App,
    wt: &'a crate::walkthrough::Walkthrough,
    cur: usize,
    near: f32,
    far: f32,
) -> Element<'a, Message> {
    if !crate::walkthrough::is_graph(wt) {
        return slot();
    }
    let all = crate::walkthrough::edges(wt);
    let name = |i: usize| -> String {
        let step = &wt.steps[i];
        step.symbol.clone().unwrap_or_else(|| step.title.clone())
    };
    // The arrow keeps a column of its own, on the name's line: when it is
    // taken starts under the name, not under the arrow.
    let name_line = iced::widget::text::LineHeight::default()
        .to_absolute(ts::BODY.into())
        .0;
    let way = |arrow: &'static str, to: usize, when: Option<&str>| -> Element<'a, Message> {
        let name = name(to);
        let msg = super::heard::said(
            &name,
            Message::Walk(WalkMsg::Goto {
                scope: wt.scope.clone(),
                step: to,
            }),
        );
        let mut said = column![
            text(name)
                .size(ts::BODY)
                .color(theme::fg())
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
        ]
        .spacing(1)
        .width(Fill);
        if let Some(when) = when {
            said = said.push(
                text(when.to_string())
                    .size(ts::SMALL)
                    .color(theme::dim())
                    .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
            );
        }
        button(
            row![
                container(text(arrow).size(ts::SMALL).color(theme::dim()))
                    .height(Length::Fixed(name_line))
                    .align_y(iced::Center),
                said,
            ]
            .spacing(6),
        )
        .style(theme::list_row(false))
        .width(Fill)
        .padding([4.0, WAY_PAD])
        .on_press(msg)
        .into()
    };
    // A group's heading, in the one style every panel's are set in.
    let head = |label: &str| -> Element<'a, Message> {
        container(super::explain_view::section_label(label))
            .padding(Padding {
                top: 8.0,
                right: WAY_PAD,
                bottom: 3.0,
                left: WAY_PAD,
            })
            .into()
    };
    let mut rows: Vec<Element<'a, Message>> = Vec::new();
    let out: Vec<&crate::walkthrough::Link> = all.iter().filter(|l| l.from == cur).collect();
    if out.len() > 1 {
        rows.push(head(tr!("Next")));
        for link in out {
            rows.push(way("→", link.to, link.when.as_deref()));
        }
    }
    // Walked: in this sitting (the trail) or an earlier one (its record).
    let walked = |i: usize| app.proj.walk.trail.contains(&i) || wt.has_walked(i);
    let into: Vec<&crate::walkthrough::Link> = all.iter().filter(|l| l.to == cur).collect();
    let missed: Vec<&&crate::walkthrough::Link> = into.iter().filter(|l| !walked(l.from)).collect();
    if into.len() > 1 && !missed.is_empty() {
        rows.push(head(tr!("Also Reached From")));
        for link in missed {
            rows.push(way("←", link.from, link.when.as_deref()));
        }
    }
    if rows.is_empty() {
        return slot();
    }
    container(Column::with_children(rows).spacing(1))
        .padding(Padding {
            top: 0.0,
            right: (far - WAY_PAD).max(0.0),
            bottom: 8.0,
            left: (near - WAY_PAD).max(0.0),
        })
        .width(Fill)
        .into()
}

/// `shown`, of the Files view, with the view's right-click menu: a
/// right-click anywhere in it opens a menu where the click was, in the
/// window — a row's own (the row says which, by its `mouse_area`), or on no
/// row the view's alone: under the rows, and where there are none. What the
/// tree leaves out is shown from it, in a folder of nothing else too.
fn with_tree_menu<'a>(shown: Element<'a, Message>) -> Element<'a, Message> {
    super::RightPress::new(shown, |at| {
        Message::Project(ProjectMsg::TreeMenuAt { x: at.x, y: at.y })
    })
    .into()
}

pub(crate) fn files_tab(app: &App) -> Element<'_, Message> {
    let Some(project) = &app.proj.project else {
        // Same centered empty-state pattern as the other tabs (Trail, Marks, …).
        // No action button here: the open/connect actions live in the centered
        // welcome hero, so the sidebar just states what's going on.
        return if app.scanning {
            loading_state(Glyph::Search, tr!("Scanning…"))
        } else if let Some(root) = &app.pending_consent {
            // The first-open sheet is up for it: "No folder open / Open a
            // folder to start reading" behind "Open teashop" said the
            // opposite of the sheet.
            let name = root
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| root.display().to_string());
            empty_state(
                Glyph::Folder,
                &tr!("Opening {name}…", name = name),
                "",
                None,
            )
        } else if app.connection.is_remote() {
            empty_state(Glyph::Remote, tr!("No Folder Open"), "", None)
        } else {
            // The welcome page beside it offers the folder to open: "Open a
            // folder to start reading" under this said it again, and the
            // status bar a third time.
            empty_state(Glyph::Folder, tr!("No Folder Open"), "", None)
        };
    };

    // A folder with nothing in it Clew reads says so: the tree stood
    // blank, as if still loading.
    // In a line: the pane beside it says why, with the way to another
    // folder — the same words in both was noise.
    // (With ignored files shown, the tree with them in it: a folder of
    // nothing but what is left out has those rows.)
    let tree = app.files_tree().unwrap_or(&project.tree);
    if tree.dirs.is_empty() && tree.files.is_empty() {
        return with_tree_menu(compact_empty_state(
            Glyph::Folder,
            tr!("Nothing Here to Read"),
        ));
    }
    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    let filter = app.file_filter.trim();
    // The row the keyboard rests on, drawn so while the tree has it.
    let cursor = app.tree_cursor_rel();
    let cursor = cursor.as_deref();
    if filter.is_empty() {
        append_tree_rows(&mut rows, tree, "", 0, app, cursor);
    } else {
        found_rows(&mut rows, filter, app, cursor);
        if rows.is_empty() {
            return with_tree_menu(empty_state(Glyph::Search, tr!("No Matches"), "", None));
        }
    }
    let tree = scrollable(
        container(
            Column::with_children(rows)
                .spacing(TREE_ROW_GAP)
                .width(Fill),
        )
        .padding(Padding {
            top: 0.0,
            right: TREE_SIDE_PAD,
            bottom: 12.0,
            left: TREE_SIDE_PAD,
        }),
    )
    .id(crate::ui::files_tree_id())
    .on_scroll(|v| {
        Message::Window(WindowMsg::FilesTreeScrolled {
            offset: v.absolute_offset().y,
            height: v.bounds().height,
        })
    })
    .direction(thin_scroll())
    .style(theme::overlay_scrollbar)
    .height(Fill);
    let tree = with_tree_menu(tree.into());
    // Something over the tree holding the keys takes them from it.
    let held_above =
        super::active_overlay(app).is_some_and(|o| o.holds_keys()) || app.tutorial.is_some();
    // Where the row the keyboard rests on is, scrolled: ⇧F10 opens its
    // menu there.
    let cursor_row_y = {
        let rows = super::tree_rows(app);
        app.tree_cursor_at(&rows).map(|at| {
            let scrolled = app.proj.tree_scroll.map_or(0.0, |(offset, _)| offset);
            at as f32 * (TREE_ROW_H + TREE_ROW_GAP) - scrolled
        })
    };
    let tree = super::tree_keys::TreeKeys::new(tree, super::files_tree_keys_id())
        .release(app.code_focused || held_above)
        .cursor_row_y(cursor_row_y);
    // All of it has a code of jump mode's, which gives it the keys; each
    // row's opens that row.
    super::jump::panel(tree, Message::Window(WindowMsg::JumpTree))
}

/// What the working tree changes in the file at `rel`, as git letters it —
/// `M`odified, `A`dded, `U`ntracked, `R`enamed, `D`eleted, `!` in conflict —
/// in a colour of its own, the letter saying it as well as the colour.
pub(crate) fn file_change_mark<'a>(app: &App, rel: &str) -> Element<'a, Message> {
    match app.proj.git_status.get(rel) {
        Some(&letter) => text(letter.to_string())
            .size(ts::SMALL)
            .font(crate::fonts::CODE)
            .color(change_color(letter))
            .into(),
        None => space().width(0).into(),
    }
}

/// How many changed files the folder `rel` holds, of those its tree shows:
/// a `__pycache__/*.pyc`, which the tree hides, or a file deleted, would
/// have marked a folder that led nowhere when opened. `node` is the folder
/// as the tree lays it out.
pub(crate) fn changed_inside(app: &App, rel: &str, node: &DirNode) -> usize {
    let inside = format!("{rel}/");
    app.proj
        .git_status
        .keys()
        .filter_map(|changed| changed.strip_prefix(&inside))
        .filter(|under| tree_holds(node, under))
        .count()
}

/// A folder holding a change: a dot, as editors mark one. `node` is the
/// folder as the tree lays it out.
fn dir_change_mark<'a>(app: &App, rel: &str, node: &DirNode) -> Element<'a, Message> {
    let changed = changed_inside(app, rel, node);
    if changed == 0 {
        return space().width(0).into();
    }
    // A drawn dot, as the trail's and the status bar's are: a "●" set in
    // text sat on the line's baseline, off its middle. Centred in the room
    // the glyph took, for the pointer to find.
    super::toolbar::tip_at(
        container(trail_dot(theme::with_alpha(theme::warning(), 0.8)))
            .center_x(Length::Fixed(8.0))
            .center_y(Length::Fixed(14.0)),
        trn!("1 changed file inside", "{n} changed files inside", changed),
        None,
        iced::widget::tooltip::Position::Right,
    )
}

/// Whether the tree under `node` shows the file at `rel`, relative to it.
/// Not a rule of folder names: a tracked file in a folder the tree leaves
/// out is listed all the same.
pub(crate) fn tree_holds(node: &DirNode, rel: &str) -> bool {
    match rel.split_once('/') {
        Some((dir, rest)) => node
            .dirs
            .iter()
            .find(|(name, _)| name == dir)
            .is_some_and(|(_, child)| tree_holds(child, rest)),
        None => node.files.iter().any(|f| f == rel),
    }
}

/// The colour of a change's letter.
fn change_color(letter: char) -> iced::Color {
    match letter {
        'A' | 'U' => theme::success(),
        'D' | '!' => theme::danger(),
        'R' => theme::info(),
        _ => theme::warning(),
    }
}

/// A row of the Files view as the keyboard walks it: its path, and whether
/// it is a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TreeRow {
    pub rel: String,
    pub dir: bool,
}

/// The rows the Files view shows, in its order: the tree with its open
/// folders' rows (as [`append_tree_rows`] lays them out), or, searched, the
/// files and folders the search found.
pub(crate) fn tree_rows(app: &App) -> Vec<TreeRow> {
    let Some(project) = &app.proj.project else {
        return Vec::new();
    };
    let filter = app.file_filter.trim();
    if !filter.is_empty() {
        return files_shown_found(app, filter)
            .into_iter()
            .map(|f| TreeRow {
                dir: f.dir.is_some(),
                rel: f.rel.into_owned(),
            })
            .collect();
    }
    fn walk(
        node: &DirNode,
        prefix: &str,
        expanded: &std::collections::HashSet<String>,
        rows: &mut Vec<TreeRow>,
    ) {
        for (name, child) in &node.dirs {
            let rel = join_rel(prefix, name);
            let open = expanded.contains(&rel);
            rows.push(TreeRow {
                rel: rel.clone(),
                dir: true,
            });
            if open {
                walk(child, &rel, expanded, rows);
            }
        }
        for name in &node.files {
            rows.push(TreeRow {
                rel: join_rel(prefix, name),
                dir: false,
            });
        }
    }
    let mut rows = Vec::new();
    walk(
        app.files_tree().unwrap_or(&project.tree),
        "",
        &app.proj.expanded,
        &mut rows,
    );
    rows
}

/// Whether the Files view shows any row for the keyboard to rest on:
/// something its search found, or, with nothing searched for, anything in
/// the project.
pub(crate) fn tree_has_rows(app: &App) -> bool {
    let Some(project) = &app.proj.project else {
        return false;
    };
    let filter = app.file_filter.trim();
    if filter.is_empty() {
        let tree = app.files_tree().unwrap_or(&project.tree);
        !tree.dirs.is_empty() || !tree.files.is_empty()
    } else {
        !files_shown_found(app, filter).is_empty()
    }
}

/// The row `rel` is drawn at in the Files view's tree with `expanded`
/// folders open — counted as [`append_tree_rows`] lays them out, each
/// folder's own row, then its rows when open, then its files; `None` while a
/// closed folder holds it.
pub(crate) fn tree_row_index(
    tree: &DirNode,
    expanded: &std::collections::HashSet<String>,
    rel: &str,
) -> Option<usize> {
    fn walk(
        node: &DirNode,
        prefix: &str,
        expanded: &std::collections::HashSet<String>,
        rel: &str,
        row: &mut usize,
    ) -> Option<usize> {
        for (name, child) in &node.dirs {
            let dir = join_rel(prefix, name);
            *row += 1;
            if expanded.contains(&dir)
                && let Some(found) = walk(child, &dir, expanded, rel, row)
            {
                return Some(found);
            }
        }
        for name in &node.files {
            if join_rel(prefix, name) == rel {
                return Some(*row);
            }
            *row += 1;
        }
        None
    }
    walk(tree, "", expanded, rel, &mut 0)
}

/// Most rows the search lists: one letter is in most paths of a large
/// project, and the list is for picking, not browsing.
const SEARCH_LIMIT: usize = 400;

/// A file or a folder the Files view's search found.
#[derive(Debug, Clone)]
pub(crate) struct Found<'a> {
    pub rel: std::borrow::Cow<'a, str>,
    /// A folder's own node of the tree; `None` for a file.
    pub dir: Option<&'a DirNode>,
}

/// What the Files view's search lists: every file and every folder whose
/// path holds what was typed (any case, its ends trimmed), at most
/// [`SEARCH_LIMIT`], best first — the one named exactly so (or at exactly
/// that path), then those whose name begins with it, those whose name
/// holds it, and last those that only a folder over them answers for. In
/// each, folders before files, as the tree sets them, the folders nearest
/// the project's own first (`src` before `docs/src`), and otherwise in the
/// tree's order. Enter in the field takes the first.
///
/// Folders were not found at all: "src" listed the hundred files under it
/// in the order they came, and the folder itself nowhere.
pub(crate) fn files_found<'a>(project: &'a crate::Project, typed: &str) -> Vec<Found<'a>> {
    found_among(
        &project.tree,
        project.files.iter().map(|file| file.rel.as_str()),
        typed,
    )
}

/// [`files_found`] of what the Files view shows: with ignored files shown
/// ([`App::files_tree`]), the folders and files of them that are listed
/// too — a `.env` in the tree is found by its name, as any row of it is.
pub(crate) fn files_shown_found<'a>(app: &'a App, typed: &str) -> Vec<Found<'a>> {
    let Some(project) = &app.proj.project else {
        return Vec::new();
    };
    let Some(tree) = app.files_tree().filter(|_| app.show_ignored) else {
        return files_found(project, typed);
    };
    found_among(
        tree,
        project
            .files
            .iter()
            .map(|file| file.rel.as_str())
            .chain(app.proj.left_out.files.iter().map(String::as_str)),
        typed,
    )
}

/// What a search of the folders of `tree` and of `files` lists
/// ([`files_found`]).
fn found_among<'a>(
    tree: &'a DirNode,
    files: impl Iterator<Item = &'a str>,
    typed: &str,
) -> Vec<Found<'a>> {
    let needle = typed.trim().to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    // How well a path answers: 0 to 3 as above, `None` where it does not.
    let rank = |rel: &str| -> Option<usize> {
        let rel = rel.to_lowercase();
        if !rel.contains(&needle) {
            return None;
        }
        let name = rel.rsplit('/').next().unwrap_or(&rel);
        Some(if name == needle || rel == needle {
            0
        } else if name.starts_with(&needle) {
            1
        } else if name.contains(&needle) {
            2
        } else {
            3
        })
    };
    fn folders<'a>(
        node: &'a DirNode,
        prefix: &str,
        rank: &impl Fn(&str) -> Option<usize>,
        found: &mut [Vec<Found<'a>>; 4],
    ) {
        for (name, child) in &node.dirs {
            let rel = join_rel(prefix, name);
            if let Some(at) = rank(&rel) {
                found[at].push(Found {
                    rel: rel.clone().into(),
                    dir: Some(child),
                });
            }
            folders(child, &rel, rank, found);
        }
    }
    let mut found: [Vec<Found<'a>>; 4] = Default::default();
    folders(tree, "", &rank, &mut found);
    for ranked in &mut found {
        ranked.sort_by_key(|folder| folder.rel.matches('/').count());
    }
    for rel in files {
        if let Some(at) = rank(rel) {
            found[at].push(Found {
                rel: rel.into(),
                dir: None,
            });
        }
    }
    found.into_iter().flatten().take(SEARCH_LIMIT).collect()
}

/// Whether the file tree's menu is open on the row for `rel`: that row is
/// ringed while it is, as the keys' row is — lit, the open file's row read
/// as the one the menu was for.
fn menu_on(app: &App, rel: &str) -> bool {
    app.proj.tree_menu.as_ref().is_some_and(|m| m.rel == rel)
}

/// What the Files view's search found ([`files_found`]), a row each: its
/// name with the folder it is in beside it, a folder under the tree's own
/// folder mark. A file's row opens it; a folder's shows it in the tree
/// ([`ProjectMsg::FolderFound`]).
fn found_rows<'a>(
    rows: &mut Vec<Element<'a, Message>>,
    typed: &str,
    app: &'a App,
    cursor: Option<&str>,
) {
    // What a row's name and folder share: the row, less its icon, the mark
    // at its end, the steps between the three, and the one from the name
    // to the folder.
    let room = (tree_row_room(app, TREE_ROW_PAD_END)
        - TREE_ICON_W
        - change_mark_room()
        - 3.0 * TREE_ROW_STEP
        - 1.0)
        .max(0.0);
    for found in files_shown_found(app, typed) {
        let rel: &str = &found.rel;
        let (folder, name) = rel.rsplit_once('/').unwrap_or(("", rel));
        // The name whole while it can be, cut at its end past that; the
        // folder what is left, its middle let go — as a file is named in
        // the lists beside this one ([`file_named`]).
        let name_shown = super::steady::elide_end(
            &crate::highlight::in_order(name),
            ts::BASE,
            crate::fonts::UI,
            room,
        );
        let left = room - super::steady::width_of(&name_shown, ts::BASE, crate::fonts::UI);
        let folder_shown = match left >= 24.0 {
            true => super::steady::cut_middle(&crate::highlight::in_order(folder), left, ts::SMALL),
            false => String::new(),
        };
        let is_current = found.dir.is_none() && app.active_viewer().is_some_and(|v| v.rel == rel);
        // Not the project's (an ignored file, shown): dim, as in the tree.
        let left_out = app.left_out_row(rel);
        let menu = Message::Project(ProjectMsg::TreeMenuFor {
            rel: rel.to_string(),
            dir: found.dir.is_some(),
        });
        let (icon, mark, press) = match found.dir {
            Some(node) => (
                quiet_icon(
                    Glyph::Folder,
                    if left_out {
                        left_out_ink()
                    } else {
                        theme::fg_muted()
                    },
                ),
                dir_change_mark(app, rel, node),
                Message::Project(ProjectMsg::FolderFound(rel.to_string())),
            ),
            None => (
                if left_out {
                    super::file_icon::file_icon_in(name, 14.0, left_out_ink())
                } else {
                    super::file_icon::file_icon(name, 14.0, theme::dim())
                },
                file_change_mark(app, rel),
                Message::Editor(EditorMsg::OpenRel {
                    rel: rel.to_string(),
                    line: None,
                }),
            ),
        };
        rows.push(
            mouse_area(
                button(
                    row![
                        icon,
                        container(
                            row![
                                text(name_shown)
                                    .size(ts::BASE)
                                    .color(if is_current {
                                        theme::fg_bright()
                                    } else if left_out {
                                        left_out_ink()
                                    } else {
                                        theme::fg()
                                    })
                                    .wrapping(Wrapping::None),
                                text(folder_shown)
                                    .size(ts::SMALL)
                                    .color(theme::dim())
                                    .wrapping(Wrapping::None),
                            ]
                            .spacing(TREE_ROW_STEP)
                            .align_y(iced::Center)
                        )
                        .width(Fill),
                        mark,
                    ]
                    .spacing(TREE_ROW_STEP)
                    // In the middle of the row's height, as the tree's rows
                    // are: left as tall as its words, it stood at the top
                    // of the row's ring and of its lit ground.
                    .height(Fill)
                    .align_y(iced::Center),
                )
                .style(theme::tree_row(
                    is_current,
                    cursor == Some(rel) || menu_on(app, rel),
                ))
                .width(Fill)
                .height(Length::Fixed(TREE_ROW_H))
                .padding([0.0, TREE_ROW_PAD_END])
                .on_press(super::heard::row(|| rel.to_string(), press)),
            )
            .on_right_press(menu)
            .into(),
        );
    }
}

/// A tree row's icon: the chrome's own line glyph in one quiet ink, in the
/// tree's fixed icon column.
fn quiet_icon(glyph: Glyph, color: iced::Color) -> Element<'static, Message> {
    container(glyph::icon(glyph, color, 14.0)).width(14).into()
}

/// How far in from the sidebar's edges the Files view's rows are, and what
/// a row keeps inside its own end.
const TREE_SIDE_PAD: f32 = 10.0;
const TREE_ROW_PAD_END: f32 = 8.0;
/// The step between the parts of a row of the Files view.
const TREE_ROW_STEP: f32 = 6.0;
/// The columns before a row's name: the chevron's, and the icon's.
const TREE_CHEVRON_W: f32 = 12.0;
const TREE_ICON_W: f32 = 14.0;

/// How wide a row of the Files view is inside its padding, `before` of it
/// kept at its start (a tree row's indent, a found row's padding): what
/// its parts are fitted into. Without it a long name ran on past the
/// row's lit ground to the sidebar's edge, over the mark of a change at
/// the row's end.
fn tree_row_room(app: &App, before: f32) -> f32 {
    (app.sidebar_width - 2.0 * TREE_SIDE_PAD - before - TREE_ROW_PAD_END).max(0.0)
}

/// What a row of the Files view keeps at its end for the mark of a change
/// — a file's letter, a folder's dot — whether it has one or not: names
/// cut to fit end on one edge.
fn change_mark_room() -> f32 {
    super::steady::width_of("M", ts::SMALL, crate::fonts::CODE).max(8.0)
}

/// Height of a row of the file tree, and the gap between rows.
pub(crate) const TREE_ROW_H: f32 = 28.0;
pub(crate) const TREE_ROW_GAP: f32 = 1.0;
/// Height of the Files view's filter field, and of every field atop a
/// sidebar view ([`side_field`]).
const FILTER_H: f32 = 30.0;
/// The size what is typed in a sidebar view's field is set at: the
/// inputs' (`TextRole::Base`).
const FIELD_SIZE: f32 = ts::BASE;
/// The room between the sidebar's views, its filter and its list.
const SIDEBAR_GAP: f32 = 12.0;

/// The file-tree mark of a file git tracks although `.gitignore` (or a
/// build-directory name) would hide it (see `fs_scan::ScanReport`).
pub(crate) const TRACKED_IGNORED_MARK: &str = tr_noop!("tracked, though ignored");

pub(crate) fn append_tree_rows<'a>(
    rows: &mut Vec<Element<'a, Message>>,
    node: &'a DirNode,
    prefix: &str,
    depth: u16,
    app: &'a App,
    cursor: Option<&str>,
) {
    let indent = 6.0 + depth as f32 * 14.0;
    let pad = Padding {
        top: 0.0,
        right: TREE_ROW_PAD_END,
        bottom: 0.0,
        left: indent,
    };
    // What a name has of its row: the row, less the chevron's column and
    // the icon's, the mark at its end, and the steps between the four. A
    // hair under, for a width rounded up.
    let name_room = (tree_row_room(app, indent)
        - TREE_CHEVRON_W
        - TREE_ICON_W
        - change_mark_room()
        - 3.0 * TREE_ROW_STEP
        - 1.0)
        .max(0.0);

    for (name, child) in &node.dirs {
        let rel = join_rel(prefix, name);
        let expanded = app.proj.expanded.contains(&rel);
        // A folder the project leaves out, shown because it is asked for:
        // dim, and a row like any other — it opens, and is read then.
        let ink = if app.left_out_row(&rel) {
            left_out_ink()
        } else {
            theme::fg_muted()
        };
        let content = row![
            container(glyph::icon(
                if expanded {
                    Glyph::ChevronDown
                } else {
                    Glyph::ChevronRight
                },
                theme::dim(),
                10.0,
            ))
            .width(12)
            .align_x(iced::Center),
            quiet_icon(Glyph::Folder, ink),
            // A name in the order it is spelled (`highlight::in_order`),
            // cut at its end where the row has no room for all of it: in
            // a place that takes the row up to the mark at its end.
            container(ts::set_in(
                text(super::steady::elide_end(
                    &crate::highlight::in_order(name),
                    ts::BASE,
                    crate::fonts::UI,
                    name_room,
                ))
                .color(ink)
                .wrapping(Wrapping::None),
                TREE_ROW_H,
                ts::INTER,
                ts::BASE,
            ))
            .width(Fill),
            dir_change_mark(app, &rel, child),
        ]
        .spacing(TREE_ROW_STEP)
        .height(Fill)
        .align_y(iced::Center);
        rows.push(
            mouse_area(
                button(content)
                    .style(theme::tree_row(
                        false,
                        cursor == Some(rel.as_str()) || menu_on(app, &rel),
                    ))
                    .width(Fill)
                    .height(Length::Fixed(TREE_ROW_H))
                    .padding(pad)
                    .on_press(super::heard::row(
                        || name.to_string(),
                        Message::Project(ProjectMsg::ToggleDir(rel.clone())),
                    )),
            )
            .on_right_press(Message::Project(ProjectMsg::TreeMenuFor {
                rel: rel.clone(),
                dir: true,
            }))
            .into(),
        );
        if expanded {
            append_tree_rows(rows, child, &rel, depth + 1, app, cursor);
        }
    }

    for name in &node.files {
        let rel = join_rel(prefix, name);
        let is_current = app.active_viewer().is_some_and(|v| v.rel == rel);
        // A file the project leaves out, shown because it is asked for:
        // dim — until it is the one being read, lit as any is.
        let left_out = !is_current && app.left_out_row(&rel);
        // A file git tracks although the ignore rules would hide it: listed
        // (what the repository contains is never invisible), and said so.
        let tracked = app
            .proj
            .tracked_ignored
            .contains(&rel)
            .then(|| crate::i18n::lookup(TRACKED_IGNORED_MARK));
        let font = if is_current {
            crate::fonts::UI_MEDIUM
        } else {
            crate::fonts::UI
        };
        // The name whole while the row has room for it, cut at its end
        // past that; what is said after it has what the name leaves.
        let name_shown =
            super::steady::elide_end(&crate::highlight::in_order(name), ts::BASE, font, name_room);
        let after_name =
            name_room - super::steady::width_of(&name_shown, ts::BASE, font) - TREE_ROW_STEP;
        let mut named = row![ts::set_in(
            text(name_shown)
                .font(font)
                .color(if is_current {
                    theme::fg()
                } else if left_out {
                    left_out_ink()
                } else {
                    theme::fg_muted()
                })
                .wrapping(Wrapping::None),
            TREE_ROW_H,
            ts::INTER,
            ts::BASE,
        )]
        .spacing(TREE_ROW_STEP)
        .align_y(iced::Center);
        // (Only where it is said: a part of no width still has its step.)
        // Cut at its end too, where it does not all fit — whole then under
        // the pointer — and left out where next to nothing of it would.
        if let Some(said) = tracked.filter(|_| after_name >= 24.0) {
            let shown = super::steady::elide_end(said, ts::CAPTION, crate::fonts::UI, after_name);
            let cut = shown != said;
            let mark: Element<'_, Message> = text(shown)
                .size(ts::CAPTION)
                .color(theme::dim())
                .wrapping(Wrapping::None)
                .into();
            named = named.push(if cut {
                super::toolbar::tip_at(mark, said, None, iced::widget::tooltip::Position::Right)
            } else {
                mark
            });
        }
        let content = row![
            space().width(TREE_CHEVRON_W), // align names under the folders' chevron column
            if left_out {
                super::file_icon::file_icon_in(name, 14.0, left_out_ink())
            } else {
                super::file_icon::file_icon(
                    name,
                    14.0,
                    if is_current {
                        theme::fg()
                    } else {
                        theme::dim()
                    },
                )
            },
            // Cut at its end where the row has no room for all of it: in
            // a place, with what is said after it, that takes the row up
            // to the mark at its end.
            container(named).width(Fill),
            file_change_mark(app, &rel),
        ]
        .spacing(TREE_ROW_STEP)
        .height(Fill)
        .align_y(iced::Center);
        let style = theme::tree_row(
            is_current,
            cursor == Some(rel.as_str()) || menu_on(app, &rel),
        );
        let menu = Message::Project(ProjectMsg::TreeMenuFor {
            rel: rel.clone(),
            dir: false,
        });
        rows.push(
            mouse_area(
                button(content)
                    .style(style)
                    .width(Fill)
                    .height(Length::Fixed(TREE_ROW_H))
                    .padding(pad)
                    .on_press(super::heard::row(
                        || name.to_string(),
                        Message::Editor(EditorMsg::OpenRel { rel, line: None }),
                    )),
            )
            .on_right_press(menu)
            .into(),
        );
    }
}

/// Room a tree row keeps for its chevron, so a row without one lines up.
pub(crate) const CHEVRON_W: f32 = 18.0;

/// A tree row's expand / collapse control: its chevron centred in a
/// square of [`CHEVRON_W`], lit under the pointer — a target a pointer
/// finds, not a glyph's width of one.
pub(crate) fn chevron<'a>(expanded: bool, msg: Message) -> Element<'a, Message> {
    button(
        container(glyph::icon(
            if expanded {
                Glyph::ChevronDown
            } else {
                Glyph::ChevronRight
            },
            theme::dim(),
            10.0,
        ))
        .center(Fill),
    )
    .style(theme::list_row(false))
    .width(Length::Fixed(CHEVRON_W))
    .height(Length::Fixed(CHEVRON_W))
    .padding(0)
    .on_press(msg)
    .into()
}

/// A file-type glyph in the embedded icon font, for inline use (breadcrumb,
/// finder rows, …).
pub(crate) fn icon_text(glyph: char, color: iced::Color, size: f32) -> iced::widget::Text<'static> {
    text(glyph.to_string())
        .font(crate::icons::ICON_FONT)
        .size(size)
        .color(color)
}

/// A fixed-width, centered file-type icon for the tree's icon column.
pub(crate) fn tree_icon(glyph: char, color: iced::Color) -> Element<'static, Message> {
    container(icon_text(glyph, color, 14.0))
        .width(18)
        .align_x(iced::alignment::Horizontal::Center)
        .into()
}

/// A centered empty / loading state: a large muted icon, a title, a subtitle,
/// and an optional action button — so every "nothing here yet" screen matches.
pub(crate) fn empty_state<'a>(
    g: Glyph,
    title: &str,
    subtitle: &str,
    action: Option<(&str, Message)>,
) -> Element<'a, Message> {
    empty_state_saying(g, title, subtitle, action.map(|(l, m)| (l.to_string(), m)))
}

/// [`empty_state`] whose action's label is made as it is drawn ("Show for
/// total()").
pub(crate) fn empty_state_saying<'a>(
    g: Glyph,
    title: &str,
    subtitle: &str,
    action: Option<(String, Message)>,
) -> Element<'a, Message> {
    empty_state_within(g, title, subtitle, action, 260.0)
}

/// [`empty_state`] for a page as wide as the window — a dialog over it, not
/// a side panel: what stands under its title has a longer line's room. A
/// reason in the server's words broke into six lines at a panel's measure.
pub(crate) fn page_empty_state<'a>(g: Glyph, title: &str, subtitle: &str) -> Element<'a, Message> {
    empty_state_within(g, title, subtitle, None, 440.0)
}

/// [`empty_state`] of a wait — what a view is being read or built from,
/// said in its middle — drawn only once the wait has lasted
/// ([`super::late::late`]): most are over before it could be read, and its
/// icon came and went in the middle of a view opened for the first time.
pub(crate) fn loading_state<'a>(g: Glyph, title: &str) -> Element<'a, Message> {
    super::late::late(title, empty_state(g, title, "", None))
}

/// [`empty_state_saying`], what stands under its title no wider than
/// `measure`.
fn empty_state_within<'a>(
    g: Glyph,
    title: &str,
    subtitle: &str,
    action: Option<(String, Message)>,
    measure: f32,
) -> Element<'a, Message> {
    let mut col = column![
        glyph::icon(g, theme::empty_state_icon(), 42.0),
        space().height(6),
        text(title.to_string())
            .size(ts::EMPHASIS)
            .color(theme::fg()),
    ]
    .spacing(4)
    .align_x(iced::Center);
    if !subtitle.is_empty() {
        col = col.push(
            container(
                text(subtitle.to_string())
                    .size(ts::BODY)
                    .color(theme::dim())
                    .align_x(iced::Center),
            )
            .max_width(measure),
        );
    }
    if let Some((label, msg)) = action {
        col = col.push(space().height(10));
        col = col.push(
            // A button at rest too: plain words until hovered, the one way
            // on from an empty page was hard to find.
            button(text(label.clone()).size(ts::BASE))
                .style(theme::secondary_button)
                .padding([7, 16])
                .on_press(super::heard::said(&label, msg)),
        );
    }
    center(col).padding(20).into()
}

/// [`empty_state`] for a small region — a panel section — where a title and
/// a 42px icon would crowd it: a small muted icon over one centered line.
pub(crate) fn compact_empty_state<'a>(g: Glyph, note: impl Into<String>) -> Element<'a, Message> {
    let col = column![
        glyph::icon(g, theme::empty_state_icon(), 22.0),
        container(
            text(note.into())
                .size(ts::SMALL)
                .color(theme::dim())
                .align_x(iced::Center)
        )
        .max_width(240),
    ]
    .spacing(8)
    .align_x(iced::Center);
    center(col).padding(16).into()
}

pub(crate) fn join_rel(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_string()
    } else {
        format!("{prefix}/{name}")
    }
}

/// The side of a match-option toggle beside the search field.
const OPTION_SIDE: f32 = 30.0;

pub(crate) fn search_tab(app: &App) -> Element<'_, Message> {
    use crate::SearchOpt;

    let input = text_input(tr!("Search Text"), &app.proj.search.query)
        .id(search_input_id())
        .on_input(|v| Message::Nav(NavMsg::SearchQueryChanged(v)))
        .on_submit(Message::Nav(NavMsg::SearchSubmitted));
    // A search under way: a mark turning inside the field, at its end —
    // as Semantic search says it, with no line of the view for it.
    let input = side_field_marked(
        input,
        &app.proj.search.query,
        app.proj
            .search
            .running
            .then(|| super::meter::spinning(Glyph::Refresh, theme::accent(), 13.0)),
    );

    // Match-option toggles: case-sensitive, whole-word, regex — as round as
    // the fields, outlined while off, filled in the accent while on. Beside
    // the field they qualify, each a square of one size, its mark centred:
    // on a row of their own under it, each as wide as its mark, they read
    // as three odd chips apart from the search.
    let chip = |label: &'static str, tip: &'static str, active: bool, opt: SearchOpt| {
        super::toolbar::tip_at(
            button(container(text(label).size(ts::BODY).font(crate::fonts::CODE)).center(Fill))
                .style(theme::toggle(active))
                .padding(0)
                .width(Length::Fixed(OPTION_SIDE))
                .height(Length::Fixed(OPTION_SIDE))
                .on_press(super::heard::said(
                    tip,
                    Message::Nav(NavMsg::SearchToggle(opt)),
                )),
            tip,
            None,
            tooltip::Position::Bottom,
        )
    };
    let options = row![
        chip(
            "Aa",
            tr!("Match Case"),
            app.proj.search.case_sensitive,
            SearchOpt::Case
        ),
        chip(
            "W",
            tr!("Whole Word"),
            app.proj.search.whole_word,
            SearchOpt::WholeWord
        ),
        chip(
            ".*",
            tr!("Regular Expression"),
            app.proj.search.regex,
            SearchOpt::Regex
        ),
    ]
    .spacing(4);

    // Include / exclude glob filters: fields as the query's is, their
    // words in sentence case as every field's are.
    let include = text_input(
        tr!("Files to include (e.g. src/**)"),
        &app.proj.search.include,
    )
    .on_input(|v| Message::Nav(NavMsg::SearchIncludeChanged(v)))
    .on_submit(Message::Nav(NavMsg::SearchSubmitted));
    let include = side_field(include, &app.proj.search.include);
    let exclude = text_input(tr!("Files to Exclude"), &app.proj.search.exclude)
        .on_input(|v| Message::Nav(NavMsg::SearchExcludeChanged(v)))
        .on_submit(Message::Nav(NavMsg::SearchSubmitted));
    let exclude = side_field(exclude, &app.proj.search.exclude);

    // A search that found nothing: said as every view says it has nothing
    // to show, in its middle — "0 matches" in small print under the fields
    // read as a count, and the Files search beside it said "No Matches".
    let nothing_found = app.proj.search.ran
        && !app.proj.search.running
        && app.proj.search.error.is_none()
        && app.proj.search.hits.is_empty();
    // Why a search could not be made (a pattern that is not one), as
    // clew-core or the host said it, in the reader's language: said in the
    // results' place, below. Nothing stands between the fields and the
    // list: a line of small grey print did — "Searching…", then how many
    // matches (the status bar says it), "Keep typing to search" after one
    // letter, an error in red — the view talking about itself over what it
    // found.
    let failed = app.proj.search.error.as_deref().map(crate::i18n::message);

    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    let hits = &app.proj.search.hits;
    let row_w = (app.sidebar_width - 2.0 * SIDE_PAD).max(0.0);
    // The line numbers' room at the rows' ends: the longest's.
    let number_w = hits.iter().map(|hit| hit.line).max().map_or(0.0, |most| {
        super::steady::width_of(&most.to_string(), ts::SMALL, crate::fonts::UI).ceil()
    });
    // What a preview has before its line number, inside the row's padding
    // and clear of the scrollbar: a longer line is cut there with an
    // ellipsis, not clipped mid-letter at the panel's edge.
    let preview_room = (row_w - HIT_INSET - HIT_END_GAP - number_w - HIT_PAD_END - 2.0).max(0.0);
    let mut first = 0;
    while first < hits.len() {
        // A file's matches, one after another as they were found.
        let rel = hits[first].rel.as_str();
        let count = hits[first..]
            .iter()
            .take_while(|hit| hit.rel == rel)
            .count();
        if first > 0 {
            rows.push(space().height(HIT_FILES_APART).into());
        }
        rows.push(search_file_row(app, first, count, row_w));
        for (i, hit) in hits.iter().enumerate().skip(first).take(count) {
            rows.push(
                button(
                    row![
                        container(search_preview(app, i, &hit.preview, preview_room))
                            .width(Fill)
                            .clip(true),
                        text(hit.line.to_string())
                            .size(ts::SMALL)
                            .color(theme::dim())
                            .wrapping(Wrapping::None),
                    ]
                    .spacing(HIT_END_GAP)
                    .align_y(iced::Center),
                )
                .style(theme::list_row(false))
                .width(Fill)
                .padding(Padding {
                    top: 2.0,
                    right: HIT_PAD_END,
                    bottom: 2.0,
                    left: HIT_INSET,
                })
                .on_press(super::heard::row(
                    || format!("{} {}", hit.rel, hit.line),
                    Message::Editor(EditorMsg::OpenHit {
                        abs: hit.abs.clone(),
                        line: hit.line,
                        at: app.proj.search.at.get(i).copied(),
                    }),
                ))
                .into(),
            );
        }
        first += count;
    }

    // A language server's list (the references to a name, its several
    // definitions) is a list of its own, headed by what it lists, with a way
    // back to the search: it took the search's place under the search's
    // own empty fields, "(references)" the only word of what it was.
    let col = match &app.proj.search.listing {
        // Named when it was made, maybe in another language: said in the
        // reader's ("References to “cents”" stayed English in French).
        Some(list) => column![
            row![
                text(crate::i18n::message(list))
                    .size(ts::BASE)
                    .color(theme::fg())
                    .wrapping(Wrapping::WordOrGlyph)
                    .width(Fill),
                super::chrome::close_button(Message::Nav(NavMsg::ListingClosed)),
            ]
            .spacing(6)
            .align_y(iced::Center)
        ],
        None => column![
            row![input, options].spacing(6).align_y(iced::Center),
            include,
            exclude
        ],
    }
    .spacing(6)
    .padding(iced::padding::right(SIDE_PAD));
    let body: Element<'_, Message> = if let Some(why) = &failed {
        container(empty_state(
            Glyph::Search,
            tr!("Could Not Search"),
            why,
            None,
        ))
        .padding(iced::padding::right(SIDE_PAD))
        .height(Fill)
        .into()
    } else if nothing_found {
        container(empty_state(Glyph::Search, tr!("No Matches"), "", None))
            .padding(iced::padding::right(SIDE_PAD))
            .height(Fill)
            .into()
    } else {
        // What is found scrolls to the sidebar's own edge, its bar where
        // Semantic search's is and every view's: inside the view's room,
        // it lay on the end of each row's ground.
        scrollable(
            Column::with_children(rows)
                .width(Fill)
                .padding(iced::padding::right(SIDE_PAD)),
        )
        .direction(thin_scroll())
        .style(theme::overlay_scrollbar)
        .height(Fill)
        .into()
    };
    column![col, body]
        .spacing(6)
        .padding(Padding {
            top: 0.0,
            right: 0.0,
            bottom: 8.0,
            left: SIDE_PAD,
        })
        .into()
}

/// A found file's icon and the step from it to its name, and so where its
/// matches begin: under its name, on one edge with it.
const HIT_FILE_ICON: f32 = 14.0;
const HIT_FILE_GAP: f32 = 6.0;
const HIT_INSET: f32 = SIDE_TEXT_X - SIDE_PAD + HIT_FILE_ICON + HIT_FILE_GAP;
/// What a row of the results keeps at its end, and before the number
/// there: a file's count of matches, a match's line.
const HIT_PAD_END: f32 = 8.0;
const HIT_END_GAP: f32 = 8.0;
/// The room between one file's matches and the next file.
const HIT_FILES_APART: f32 = 6.0;

/// A file named in a sidebar list — the Search view's results, the Docs
/// list — as the Progress view names one: its icon, its name, then the
/// folder it is in, dim, `gap` between them, in `room`. The name is whole
/// while it can be, cut at its end past that; the folder has what is
/// left, its middle let go as every place cut is, and is left out where
/// that is next to nothing.
pub(crate) fn file_named<'a>(rel: &str, room: f32, gap: f32) -> iced::widget::Row<'a, Message> {
    let font = crate::fonts::UI;
    let (folder, name) = rel.rsplit_once('/').unwrap_or(("", rel));
    let room = (room - HIT_FILE_ICON - gap).max(0.0);
    let name_shown =
        super::steady::elide_end(&crate::highlight::in_order(name), ts::BASE, font, room);
    let left = room - super::steady::width_of(&name_shown, ts::BASE, font) - gap;
    let folder_shown = match left >= 24.0 {
        true => super::steady::cut_middle(&crate::highlight::in_order(folder), left, ts::SMALL),
        false => String::new(),
    };
    row![
        super::file_icon::file_icon(name, HIT_FILE_ICON, theme::dim()),
        text(name_shown)
            .size(ts::BASE)
            .color(theme::fg())
            .wrapping(Wrapping::None),
        text(folder_shown)
            .size(ts::SMALL)
            .color(theme::dim())
            .wrapping(Wrapping::None),
    ]
    .spacing(gap)
    .align_y(iced::Center)
}

/// A file of the Search view's results, over its matches: named as
/// [`file_named`] names one, with how many matches it has at its end, a
/// bare number. It opens the file at its first match. The file was its
/// whole path in small grey print, dimmer than the lines under it and cut
/// off at the panel's edge before its name. Said by its name, and not one
/// of the results counted under it: counted, "the second result" was the
/// first, and every one after a file one further off.
fn search_file_row(app: &App, first: usize, count: usize, row_w: f32) -> Element<'_, Message> {
    let hit = &app.proj.search.hits[first];
    let matches = super::docs_stats::fmt_thousands(count);
    let room = (row_w
        - (SIDE_TEXT_X - SIDE_PAD)
        - HIT_END_GAP
        - super::steady::width_of(&matches, ts::SMALL, crate::fonts::UI).ceil()
        - HIT_PAD_END)
        .max(0.0);
    let words = file_named(&hit.rel, room, HIT_FILE_GAP);
    button(
        row![
            container(words).width(Fill).clip(true),
            text(matches)
                .size(ts::SMALL)
                .color(theme::fg_muted())
                .wrapping(Wrapping::None),
        ]
        .spacing(HIT_END_GAP)
        .align_y(iced::Center),
    )
    .style(theme::list_row(false))
    .width(Fill)
    .padding(Padding {
        top: 4.0,
        right: HIT_PAD_END,
        bottom: 4.0,
        left: SIDE_TEXT_X - SIDE_PAD,
    })
    .on_press(super::heard::said_with(
        || hit.rel.to_string(),
        Message::Editor(EditorMsg::OpenHit {
            abs: hit.abs.clone(),
            line: hit.line,
            at: app.proj.search.at.get(first).copied(),
        }),
    ))
    .into()
}

/// A result's preview: in its language's colours once they have come
/// (`SearchState::styled`), what the search matched — or the symbol a
/// reference list is of — marked as the code view marks a find. It was
/// plain text, and the reader had to look for the match along the line.
fn search_preview<'a>(app: &'a App, i: usize, preview: &'a str, room: f32) -> Element<'a, Message> {
    // As the code view draws the line, wherever the preview came from — the
    // server's search, a reference read from disk or from an open pane: a
    // direction control in it reordered it here.
    let shown = crate::highlight::line_in_order(preview);
    let styled = app
        .proj
        .search
        .styled
        .get(i)
        // Only colours of the text shown: a preview read again since keeps
        // its plain look until its own arrive.
        .filter(|spans| spans.iter().map(|(t, _)| t.as_str()).collect::<String>() == *shown);
    let plain = [(shown.to_string(), None)];
    let spans: &[(String, Option<u8>)] = match styled {
        Some(spans) => spans,
        None => &plain,
    };
    // Found in the whole line where it could be read; else as matched in
    // the preview itself.
    let in_line = app
        .proj
        .search
        .marks
        .get(i)
        .and_then(Option::as_ref)
        .filter(|_| *shown == *preview);
    let marks = match in_line {
        Some(marks) => marks.clone(),
        None => app
            .proj
            .search
            .matcher
            .as_ref()
            .map(|m| m.ranges_in_preview(&shown))
            .unwrap_or_default(),
    };
    let pieces = fit_pieces(mark_spans(spans, &marks), &shown, room);
    // At the strength the code view marks a find that is not the current
    // one: stronger, a column of marks was the loudest thing in the window.
    let mark = theme::with_alpha(theme::find(), 0.28);
    let spans: Vec<iced::widget::text::Span<'static, Message>> = pieces
        .into_iter()
        .map(|(piece, style, marked)| {
            let span = iced::widget::span(piece)
                .color(
                    style
                        .and_then(crate::highlight::style_color)
                        .unwrap_or(theme::code_fg()),
                )
                .size(ts::BODY);
            if marked {
                span.background(mark).border(iced::border::rounded(2))
            } else {
                span
            }
        })
        .collect();
    iced::widget::rich_text(spans)
        .wrapping(Wrapping::None)
        .into()
}

/// `pieces` of `shown` as they fit in `room`: whole, or as many of their
/// characters as `steady::cut` keeps, an ellipsis after them — each piece
/// keeping its colour and its mark.
pub(crate) fn fit_pieces(
    pieces: Vec<(String, Option<u8>, bool)>,
    shown: &str,
    room: f32,
) -> Vec<(String, Option<u8>, bool)> {
    // One look-up a row once cut: the cut is kept (`steady::cut`).
    let cut = super::steady::cut(shown, room, ts::BODY, crate::fonts::UI);
    if cut == shown {
        return pieces;
    }
    let mut keep = cut.chars().count().saturating_sub(1);
    let mut out = Vec::new();
    for (piece, style, marked) in pieces {
        if keep == 0 {
            break;
        }
        let n = piece.chars().count();
        if n <= keep {
            keep -= n;
            out.push((piece, style, marked));
        } else {
            out.push((piece.chars().take(keep).collect(), style, marked));
            keep = 0;
        }
    }
    out.push(("…".to_string(), None, false));
    out
}

/// `spans` cut where `marks` (byte ranges of their joined text) begin and
/// end: each piece with its style, and whether a mark covers it.
pub(crate) fn mark_spans(
    spans: &[(String, Option<u8>)],
    marks: &[(usize, usize)],
) -> Vec<(String, Option<u8>, bool)> {
    let mut out = Vec::new();
    let mut at = 0;
    for (text, style) in spans {
        let end = at + text.len();
        let mut cuts: Vec<usize> = marks
            .iter()
            .flat_map(|&(s, e)| [s, e])
            .filter(|&c| c > at && c < end && text.is_char_boundary(c - at))
            .collect();
        cuts.sort_unstable();
        cuts.dedup();
        let mut from = at;
        for c in cuts.into_iter().chain(std::iter::once(end)) {
            if c > from {
                let marked = marks.iter().any(|&(s, e)| s <= from && c <= e);
                out.push((text[from - at..c - at].to_string(), *style, marked));
                from = c;
            }
        }
        at = end;
    }
    out
}

/// Label a history entry: the symbol name recorded at nav time (stable as lines
/// shift), else `file:line`. Jumps land on symbol lines, so most read as names.
pub(crate) fn loc_label(loc: &crate::history::Loc, label: Option<&str>) -> String {
    if let Some(name) = label {
        return name.to_string();
    }
    file_stop_label(loc)
}

/// A trail stop as the trail's views name it: a function with `()` — as the
/// reading trail over the code says it; the sidebar said "cents" where the
/// row over the code said "cents()" — anything else by its name, a file by
/// its file name and line.
pub(crate) fn stop_label(app: &App, loc: &crate::history::Loc, label: Option<&str>) -> String {
    // The functions of that name in the stop's file, by the line each
    // starts on.
    let starts: Option<Vec<usize>> = label.and_then(|name| {
        let symbols = app.proj.symbol_index_by_file.get(&loc.path)?;
        let starts: Vec<usize> = symbols
            .iter()
            .filter(|s| s.name == name && crate::outline::is_callable(&s.kind))
            .map(|s| s.line)
            .collect();
        (!starts.is_empty()).then_some(starts)
    });
    match (label, starts) {
        // Inside the function, not at its head: its line too, as a stop
        // noted by line says it — two stops in give_back() read as the same
        // place twice.
        (Some(name), Some(starts)) => {
            let said = crate::app::explain::called_said(&loc.path, name);
            match loc.line {
                Some(line) if !starts.contains(&line) => format!("{said}:{line}"),
                _ => said,
            }
        }
        // A stop recorded by its line: the function it was in, and the
        // line — "pricing.py:20" did not say it was inside discounts().
        (None, _) => match loc
            .line
            .and_then(|line| Some((app.function_around(&loc.path, line)?, line)))
        {
            Some((name, line)) => {
                let said = crate::app::explain::called_said(&loc.path, &name);
                format!("{said}:{line}")
            }
            None => loc_label(loc, label),
        },
        _ => loc_label(loc, label),
    }
}

/// A file's stop: its name, and its line when it has one.
fn file_stop_label(loc: &crate::history::Loc) -> String {
    let base = loc.path.file_name().and_then(|s| s.to_str()).unwrap_or("?");
    match loc.line {
        Some(l) => format!("{base}:{l}"),
        None => base.to_string(),
    }
}

/// One stop of the trail as its view lists it.
struct TrailStop {
    visit: crate::history::Visit,
    /// Its name ([`stop_label`]).
    name: String,
    /// Its file, by its path in the project.
    rel: String,
    /// Whether it is a place in its file — a function, a type, a line in
    /// one — and not the file itself.
    inside: bool,
    /// Whether the row over it is the stop it was reached from, in its own
    /// lane: the rail runs up to that one.
    follows: bool,
    /// Whether the stop it was reached from is in the same file: it need
    /// not say its own.
    same_file: bool,
    /// Whether the rail runs on down from it: to the stop reached from it,
    /// or, from a fork, to its branches.
    leads: bool,
}

/// The trail's stops for its view, in the tree's order: those of `visits`
/// whose file is still there.
fn trail_stops(app: &App, visits: Vec<crate::history::Visit>) -> Vec<TrailStop> {
    use crate::history::Guide;
    let mut stops: Vec<TrailStop> = Vec::with_capacity(visits.len());
    // The file of the last stop at each depth: a stop was reached from the
    // last one a level up.
    let mut files: Vec<String> = Vec::new();
    for visit in visits {
        let rel = rel_of(app, &visit.loc.path);
        let same_file = visit.depth > 0 && files.get(visit.depth - 1) == Some(&rel);
        files.truncate(visit.depth);
        files.push(rel.clone());
        // Files found no longer there are left out of it, as the sheet's
        // trail row leaves them: listed here, a press on one said only the
        // system's error.
        if app.proj.gone_files.contains(&visit.loc.path) {
            continue;
        }
        // A fork's branch begins a lane in: its way comes from the fork's.
        let begins_branch = matches!(visit.guides.last(), Some(Guide::Tee | Guide::Elbow));
        let over = stops.last().map(|s| &s.visit);
        let follows =
            !begins_branch && over.is_some_and(|over| !over.forks && over.depth + 1 == visit.depth);
        if let Some(last) = stops.last_mut() {
            last.leads = follows || (last.visit.forks && last.visit.depth + 1 == visit.depth);
        }
        let inside = visit.label.is_some()
            || visit
                .loc
                .line
                .is_some_and(|line| app.function_around(&visit.loc.path, line).is_some());
        stops.push(TrailStop {
            name: stop_label(app, &visit.loc, visit.label.as_deref()),
            rel,
            inside,
            follows,
            same_file,
            leads: false,
            visit,
        });
    }
    stops
}

/// What a trail row says beside its name, dimmer: for a file, the folder it
/// is in; for a place in a file, the file. ("pricing.py" over
/// "teashop/pricing.py" said its name twice.)
fn trail_where(stop: &TrailStop) -> &str {
    if stop.inside {
        return &stop.rel;
    }
    stop.rel.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// A trail row's words in `room`: its name, and where it is beside it,
/// when that is to be said (`place`) — after its file's icon in the list
/// of what a search found (`icon`), as a file found is listed. On one line,
/// a tree row's: each stop took two, its file's path under its name, the
/// same path down a whole run of stops in one file, and every one the same
/// sheet-of-paper icon, a file or not. The name first, cut with an ellipsis
/// where the line ends; where it is in what room the name leaves, its
/// middle let go, or not at all in next to none — clipped, a narrow panel
/// left two letters of a path before the row's end.
fn trail_words<'a>(stop: &TrailStop, icon: bool, place: bool, room: f32) -> Element<'a, Message> {
    // The place being read is the row lit as the open file is: its name
    // darker, in the medium weight, the others' as the file tree's.
    let (face, color) = if stop.visit.is_current {
        (crate::fonts::UI_MEDIUM, theme::fg())
    } else {
        (crate::fonts::UI, theme::fg_muted())
    };
    let mut room = room;
    let mut words = Row::new().spacing(TRAIL_GAP).align_y(iced::Center);
    if icon {
        let file = stop.rel.rsplit('/').next().unwrap_or(&stop.rel);
        words = words.push(super::file_icon::file_icon(file, TRAIL_ICON, theme::dim()));
        room -= TRAIL_ICON + TRAIL_GAP;
    }
    let name = super::steady::cut(&stop.name, room.max(0.0), ts::BASE, face);
    let left = room - super::steady::width_of(&name, ts::BASE, face) - TRAIL_GAP;
    words = words.push(
        text(name)
            .size(ts::BASE)
            .font(face)
            .color(color)
            .wrapping(Wrapping::None),
    );
    let said = trail_where(stop);
    if place && !said.is_empty() && left >= FOUND_PLACE_MIN {
        words = words.push(
            text(super::steady::cut_middle(said, left, ts::SMALL))
                .size(ts::SMALL)
                .color(theme::dim())
                .wrapping(Wrapping::None),
        );
    }
    container(words).clip(true).width(Fill).into()
}

/// A found stop's file icon, and the gap between the parts of a trail
/// row's words.
const TRAIL_ICON: f32 = 14.0;
const TRAIL_GAP: f32 = 6.0;
/// What a trail row keeps each side of its words, inside its band.
const TRAIL_PAD_END: f32 = 4.0;
/// A fork's fold: its chevron, and the room round it.
const TRAIL_FOLD_ICON: f32 = 10.0;
const TRAIL_FOLD_PAD: f32 = 5.0;
/// Between a folded fork's count and its chevron.
const TRAIL_FOLD_GAP: f32 = 3.0;

/// The Reading trail: where the reader has been, under a search of it.
/// Backtracking then exploring elsewhere branches (the old path is kept),
/// so this is the whole trail, drawn as a walkthrough's stops are: a dot
/// for each on a rail, one to a row, a fork's branches each a lane in from
/// it. A stop is pressed to go back to it. With something typed, the stops
/// it names in the trail's place, the newest first, each place once.
///
/// No name stands over it, nor a "Clear" beside one: the strip says which
/// view this is, and the trail is emptied from the command palette.
pub(crate) fn trail_tab(app: &App) -> Element<'_, Message> {
    // No project: nowhere to have been.
    if app.proj.project.is_none() {
        return empty_state(Glyph::Route, tr!("No Reading Trail"), "", None);
    }
    let search = search_box(
        tr!("Search Trail"),
        &app.proj.trail_query,
        Some(super::trail_search_id()),
        |query| Message::Reading(ReadingMsg::TrailSearch(query)),
        None,
        Message::Reading(ReadingMsg::TrailSearch(String::new())),
        None,
    );
    // The field, and beside it what empties the trail.
    let head = search_row(search, trail_clear(app));
    let words = search_words(&app.proj.trail_query);
    let searching = !words.is_empty();
    // A search looks through the folded branches too.
    let visits = if searching {
        app.proj.history.flatten()
    } else {
        app.proj.history.flatten_with(&app.proj.trail_collapsed)
    };
    let stops = trail_stops(app, visits);
    if stops.is_empty() {
        return record_empty(head, Glyph::Route, tr!("No Reading Trail"));
    }
    let jump = |stop: &TrailStop| {
        let said = stop.name.clone();
        super::heard::row(
            move || said,
            Message::Reading(ReadingMsg::HistoryJump {
                id: stop.visit.id,
                loc: stop.visit.loc.clone(),
            }),
        )
    };
    // The row's band is as wide as the file tree's, and as tall; its first
    // mark at the sidebar's line for words.
    let band = |words: Element<'static, Message>, current: bool, press: Message| {
        button(words)
            .style(theme::list_row(current))
            .width(Fill)
            .height(Length::Fixed(TREE_ROW_H))
            .padding(Padding {
                top: 0.0,
                right: TRAIL_PAD_END,
                bottom: 0.0,
                left: SIDE_TEXT_X - SIDE_PAD,
            })
            .on_press(press)
    };
    // What a row's words have, inside the list's inset and the band's own,
    // a little clear of the band's end.
    let room = app.sidebar_width - 2.0 * SIDE_PAD - (SIDE_TEXT_X - SIDE_PAD) - TRAIL_PAD_END - 2.0;
    // The stops the place being read was reached through: a folded fork
    // that holds it is marked as it is.
    let through = app.proj.history.current_path();

    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    if searching {
        // Each place once — a file gone back to six times is six stops —
        // by the stop being read, else its newest; the newest first.
        let mut found: Vec<&TrailStop> = stops
            .iter()
            .filter(|stop| {
                let (name, rel) = (stop.name.to_lowercase(), stop.rel.to_lowercase());
                words
                    .iter()
                    .all(|word| name.contains(word.as_str()) || rel.contains(word.as_str()))
            })
            .collect();
        found.sort_by_key(|stop| std::cmp::Reverse((stop.visit.is_current, stop.visit.id)));
        let mut seen: std::collections::HashSet<(&str, &str)> = Default::default();
        found.retain(|stop| seen.insert((stop.rel.as_str(), stop.name.as_str())));
        found.sort_by_key(|stop| std::cmp::Reverse(stop.visit.id));
        if found.is_empty() {
            return record_empty(head, Glyph::Search, tr!("No Matches"));
        }
        for stop in found {
            rows.push(
                band(
                    row![trail_words(stop, true, true, room)]
                        .height(Fill)
                        .align_y(iced::Center)
                        .into(),
                    stop.visit.is_current,
                    jump(stop),
                )
                .into(),
            );
        }
    }
    for stop in stops.iter().filter(|_| !searching) {
        let v = &stop.visit;
        // A lane in for each fork above it — a hop that just followed the
        // one before stays in its lane — and capped: past ~8 branches a
        // deep one would push its name off the panel's right edge.
        let shown = v.indent.min(TRAIL_MAX_STEPS);
        let lead_w = (shown + 1) as f32 * TRAIL_STEP;
        // Its dot on the rail, the ways to and from it, and the lanes of
        // the forks above it running by: the dots stood apart, a list of
        // bullets, with lines only where the trail forked.
        let lead = iced::widget::canvas(TrailLead {
            guides: v.guides[..shown].to_vec(),
            follows: stop.follows,
            leads: stop.leads,
            // Folded over the place being read, it stands for it.
            current: v.is_current || (v.collapsed && through.contains(&v.id)),
        })
        .width(Length::Fixed(lead_w))
        .height(Fill);
        // A fork's fold, at the row's end, so every stop keeps its dot: it
        // stood in the dot's place, the one stop of the rail with none.
        // Folded, it says how many stops it hides: a fold alone said only
        // that something was under it.
        let hides = (v.collapsed && v.hidden > 0).then(|| format!("+{}", v.hidden));
        let mut words_room = room - lead_w - TRAIL_WORDS_GAP;
        let fold = (v.has_children && (v.forks || v.collapsed)).then(|| {
            let does = if v.collapsed {
                tr!("Show Its Branches")
            } else {
                tr!("Hide Its Branches")
            };
            words_room -= TRAIL_WORDS_GAP + TRAIL_FOLD_ICON + 2.0 * TRAIL_FOLD_PAD;
            if let Some(hides) = &hides {
                words_room -=
                    super::steady::width_of(hides, ts::SMALL, crate::fonts::UI) + TRAIL_FOLD_GAP;
            }
            let face = Row::new()
                .extend(hides.map(|hides| {
                    text(hides)
                        .size(ts::SMALL)
                        .color(theme::dim())
                        .wrapping(Wrapping::None)
                        .into()
                }))
                .push(glyph::icon(
                    if v.collapsed {
                        Glyph::ChevronRight
                    } else {
                        Glyph::ChevronDown
                    },
                    theme::dim(),
                    TRAIL_FOLD_ICON,
                ))
                .spacing(TRAIL_FOLD_GAP)
                .align_y(iced::Center);
            let fold = button(face)
                .style(theme::list_row(false))
                .padding([3.0, TRAIL_FOLD_PAD])
                .on_press(super::heard::said_to(
                    does,
                    &stop.name,
                    Message::Reading(ReadingMsg::TrailToggleCollapse {
                        id: v.id,
                        loc: v.loc.clone(),
                    }),
                ));
            super::toolbar::tip_at(fold, does, None, tooltip::Position::Bottom)
        });
        rows.push(
            band(
                Row::new()
                    .push(lead)
                    // A place in a file says its file only where the trail
                    // comes to it from another.
                    .push(trail_words(stop, false, !stop.same_file, words_room))
                    .extend(fold)
                    .spacing(TRAIL_WORDS_GAP)
                    .height(Fill)
                    .align_y(iced::Center)
                    .into(),
                v.is_current,
                jump(stop),
            )
            .into(),
        );
    }
    // No room between the rows, so the rail runs on unbroken from one to
    // the next.
    column![
        head,
        scrollable(Column::with_children(rows).padding(Padding {
            top: 0.0,
            right: SIDE_PAD,
            bottom: 8.0,
            left: SIDE_PAD,
        }))
        .id(super::trail_scroll_id())
        .direction(thin_scroll())
        .style(theme::overlay_scrollbar)
        .height(Fill),
    ]
    .into()
}

/// The trail emptied, from beside its search: a bin in a square the
/// field's height, as Search's options are beside theirs. One press, with
/// nothing asked first — and in the bin's place, until a new trail begins,
/// the way to bring back the one just cleared. With no stop to clear it
/// stays, faded. ("Clear" stood as a word over the list, beside the view's
/// name; then only among the commands, where it was not looked for.)
fn trail_clear<'a>(app: &App) -> Element<'a, Message> {
    let stops = app.proj.history.current_loc().is_some();
    if !stops && app.proj.trail_cleared.is_some() {
        return beside_search(
            Glyph::Undo,
            tr!("Bring the Trail Back"),
            Some(Message::Reading(ReadingMsg::HistoryRestore)),
        );
    }
    beside_search(
        Glyph::Bin,
        tr!("Clear the Trail"),
        stops.then_some(Message::Reading(ReadingMsg::HistoryClear)),
    )
}

/// A view's search with what acts on its list beside it, as Search's
/// options stand beside its field: at the sidebar's line for boxes, with
/// the room under it the views keep before their lists. The Reading
/// Trail's and Value Flow's, each from the one place.
pub(crate) fn search_row<'a>(
    search: Element<'a, Message>,
    beside: Element<'a, Message>,
) -> Element<'a, Message> {
    container(row![search, beside].spacing(6).align_y(iced::Center))
        .padding(Padding {
            top: 0.0,
            right: SIDE_PAD,
            bottom: SIDEBAR_GAP,
            left: SIDE_PAD,
        })
        .into()
}

/// What acts on a view's list, beside its search ([`search_row`]): `glyph`
/// in a square the field's height, as Search's options are beside theirs,
/// named `does` where the pointer rests. One press, with nothing asked
/// first; with nothing to act on (no `msg`) it stays, faded.
pub(crate) fn beside_search<'a>(
    glyph: Glyph,
    does: &'static str,
    msg: Option<Message>,
) -> Element<'a, Message> {
    let mark = if msg.is_some() {
        glyph::icon(glyph, theme::fg_muted(), BESIDE_ICON)
    } else {
        glyph::icon_faded(
            glyph,
            theme::fg_muted(),
            BESIDE_ICON,
            super::toolbar::DISABLED_OPACITY,
        )
    };
    super::toolbar::tip_at(
        button(container(mark).center(Fill))
            .style(theme::toggle(false))
            .padding(0)
            .width(Length::Fixed(OPTION_SIDE))
            .height(Length::Fixed(OPTION_SIDE))
            .on_press_maybe(msg.map(|msg| super::heard::said(does, msg))),
        does,
        None,
        tooltip::Position::Bottom,
    )
}

/// The mark of what stands beside a view's search: a bin, and the arrow
/// that takes the trail's place.
const BESIDE_ICON: f32 = 14.0;

/// The ink of a row the project leaves out, in the Files view: fainter
/// than a row of the project's, its name and its mark alike.
fn left_out_ink() -> iced::Color {
    theme::with_alpha(theme::dim(), 0.62)
}

/// A lane of the trail: a fork's branches are each one in from it, as a
/// walkthrough's are.
const TRAIL_STEP: f32 = 14.0;
/// From a stop's lane to its words.
const TRAIL_WORDS_GAP: f32 = 7.0;
/// The most lanes the trail steps in: past ~8 branches a deep one would
/// push the row off the panel's right edge.
const TRAIL_MAX_STEPS: usize = 8;

/// A trail row's part of the rail, drawn as a walkthrough's is
/// ([`super::walkgraph`]): the lanes of the forks above it
/// ([`crate::history::Guide`], a [`TRAIL_STEP`] each), the way into its
/// dot, its dot, and the way on from it.
struct TrailLead {
    guides: Vec<crate::history::Guide>,
    /// The rail runs up from its dot, to the stop over it.
    follows: bool,
    /// The rail runs down from its dot.
    leads: bool,
    /// The place being read: its dot in the accent.
    current: bool,
}

impl iced::widget::canvas::Program<Message> for TrailLead {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: iced::Rectangle,
        _cursor: iced::advanced::mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        use super::walkgraph::{BEND, DOT_CLEAR, DOT_R, RAIL_W, rail_color};
        use crate::history::Guide;
        use iced::widget::canvas::{Frame, Path, Stroke};
        let mut frame = Frame::new(renderer, bounds.size());
        let pen = Stroke::default()
            .with_width(RAIL_W)
            .with_color(rail_color());
        let (h, mid) = (bounds.height, (bounds.height / 2.0).round());
        let p = iced::Point::new;
        let lane = |i: usize| i as f32 * TRAIL_STEP + TRAIL_STEP / 2.0;
        for (i, guide) in self.guides.iter().enumerate() {
            let x = lane(i);
            // The fork's lane: on past this row to a later branch, or as
            // far as where its last branch turns off.
            match guide {
                Guide::Clear => {}
                Guide::Through | Guide::Tee => frame.stroke(&Path::line(p(x, 0.0), p(x, h)), pen),
                Guide::Elbow => frame.stroke(&Path::line(p(x, 0.0), p(x, mid - BEND)), pen),
            }
            // A branch begins: out of the fork's lane into the next, down
            // to its dot.
            if matches!(guide, Guide::Tee | Guide::Elbow) {
                let to = lane(i + 1);
                frame.stroke(
                    &Path::new(|path| {
                        path.move_to(p(x, mid - BEND));
                        path.bezier_curve_to(
                            p(x, mid - BEND * 0.3),
                            p(to, mid - BEND * 0.7),
                            p(to, mid - DOT_CLEAR),
                        );
                    }),
                    pen,
                );
            }
        }
        let x = lane(self.guides.len());
        if self.follows {
            frame.stroke(&Path::line(p(x, 0.0), p(x, mid - DOT_CLEAR)), pen);
        }
        if self.leads {
            frame.stroke(&Path::line(p(x, mid + DOT_CLEAR), p(x, h)), pen);
        }
        // Every stop of the trail has been read: its dot filled, as a
        // walkthrough's walked stops are.
        let dot = Path::circle(p(x, mid), DOT_R);
        let color = if self.current {
            theme::accent()
        } else {
            theme::fg_muted()
        };
        frame.fill(&dot, color);
        frame.stroke(&dot, Stroke::default().with_width(RAIL_W).with_color(color));
        vec![frame.into_geometry()]
    }
}

/// One row of the Notes view: a note, where it is, and what it is kept on.
struct NoteRow<'a> {
    rel: &'a str,
    /// Its 1-based line: a line's own, a symbol's as its file now has it —
    /// none for a symbol no longer there.
    line: Option<usize>,
    at: crate::app::NoteAt,
    /// What is there: the symbol's name, or the line as it read.
    what: &'a str,
    text: &'a str,
}

/// Every note the reader has written in the project, file by file and down
/// each file: on a symbol — one ticked as understood with nothing written
/// is no note — or on a line.
fn note_rows(app: &App) -> Vec<NoteRow<'_>> {
    use crate::app::NoteAt;
    let on_symbols = || app.proj.notes.iter().filter(|n| !n.text.trim().is_empty());
    // An open file's symbols by the names notes are kept under, worked out
    // once a file, not once a note.
    let mut open: std::collections::HashMap<&str, std::collections::HashMap<String, usize>> =
        Default::default();
    for v in app.proj.panes.iter().flatten() {
        if on_symbols().any(|n| n.rel == v.rel) {
            open.entry(v.rel.as_str()).or_insert_with(|| {
                crate::notes::note_keys(&v.symbols)
                    .into_iter()
                    .zip(v.symbols.iter().map(|s| s.line))
                    .collect()
            });
        }
    }
    let mut rows: Vec<NoteRow<'_>> = on_symbols()
        .map(|n| NoteRow {
            rel: &n.rel,
            line: open
                .get(n.rel.as_str())
                .and_then(|lines| lines.get(&n.symbol).copied())
                .or_else(|| app.indexed_symbol_line(&n.rel, &n.symbol)),
            at: NoteAt::Symbol(n.symbol.clone()),
            what: &n.symbol,
            text: n.text.trim(),
        })
        .chain(app.proj.bookmarks.iter().map(|b| NoteRow {
            rel: &b.rel,
            line: Some(b.line),
            at: NoteAt::Line(b.line),
            what: &b.preview,
            text: b.note.as_deref().unwrap_or_default().trim(),
        }))
        .collect();
    // A symbol no longer there, after its file's others. (The sort keeps
    // the order given where two are alike: on one line, the symbol's note
    // before the line's own.)
    rows.sort_by(|a, b| {
        let line = |row: &NoteRow<'_>| row.line.unwrap_or(usize::MAX);
        a.rel.cmp(b.rel).then(line(a).cmp(&line(b)))
    });
    rows
}

/// Whether a note is one the search finds: every word typed is in what it
/// says, what it is on, or its file's path, in any case.
fn note_found(note: &NoteRow<'_>, words: &[String]) -> bool {
    let said = format!("{}\n{}\n{}", note.text, note.what, note.rel).to_lowercase();
    words.iter().all(|word| said.contains(word.as_str()))
}

/// The room a note row's line number has at the row's start, set to the
/// right as a gutter's numbers are — to the left in room for five digits,
/// a line's number stood a word's width from what it numbered.
const NOTE_LINE_W: f32 = 26.0;
/// The room between a note row's line number and what is there.
const NOTE_LINE_GAP: f32 = 8.0;
/// A note row's padding inside its band, left and right.
const NOTE_ROW_PAD: f32 = 4.0;

/// The room between the parts of a record view's head: History's.
const RECORD_HEAD_GAP: f32 = 6.0;

/// The head of a view of the reader's own record — the Notes view's, the
/// Progress view's: its search, and across the view under it the switch
/// between the open file's and the project's, laid out as History's head
/// is — and under that what `more` the view narrows its list by. Nothing
/// over the field: a heading stood there, the view's name over its list.
pub(crate) fn record_head<'a>(
    search: Element<'a, Message>,
    level: crate::ReadLevel,
    pick: fn(crate::ReadLevel) -> Message,
    more: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    use crate::ReadLevel;
    let switch = super::form::segmented_across([
        (
            tr!("This File").to_string(),
            level == ReadLevel::File,
            pick(ReadLevel::File),
        ),
        (
            tr!("Project").to_string(),
            level == ReadLevel::Project,
            pick(ReadLevel::Project),
        ),
    ]);
    container(
        column![search, switch]
            .extend(more)
            .spacing(RECORD_HEAD_GAP),
    )
    .padding(Padding {
        top: 0.0,
        right: SIDE_PAD,
        bottom: SIDEBAR_GAP,
        left: SIDE_PAD,
    })
    .into()
}

/// A record view with nothing to list: its head, and in the list's place
/// what there is none of.
pub(crate) fn record_empty<'a>(
    head: Element<'a, Message>,
    glyph: Glyph,
    title: &str,
) -> Element<'a, Message> {
    column![
        head,
        container(empty_state(glyph, title, "", None)).height(Fill),
    ]
    .into()
}

/// What is typed in a search, as the words it looks for: each, in any case.
pub(crate) fn search_words(query: &str) -> Vec<String> {
    query.split_whitespace().map(str::to_lowercase).collect()
}

/// The Notes view: every note the reader has written — on a symbol, which
/// its note follows through edits to the file, or on a line — in the open
/// file or, file by file, in the project, under a search of them and the
/// switch between the two. One list: there were two, the notes on symbols
/// under the open file's outline in "Your notes", and "Bookmarks", lines
/// marked with or without a note — the same thing kept twice, a bookmark's
/// note shown again under a heading of its own in the other.
pub(crate) fn notes_tab(app: &App) -> Element<'_, Message> {
    use crate::ReadLevel;
    // No project: none of its notes to search, or to switch between.
    if app.proj.project.is_none() {
        return empty_state(Glyph::Note, tr!("No Notes"), "", None);
    }
    let level = app.proj.notes_level;
    let head = record_head(
        search_box(
            tr!("Search Notes"),
            &app.proj.notes_query,
            Some(super::notes_search_id()),
            |query| Message::Reading(ReadingMsg::NotesSearch(query)),
            None,
            Message::Reading(ReadingMsg::NotesSearch(String::new())),
            None,
        ),
        level,
        |level| Message::Reading(ReadingMsg::NotesLevel(level)),
        None,
    );
    let open = app.active_viewer().map(|v| v.rel.as_str());
    if level == ReadLevel::File && open.is_none() {
        return record_empty(head, Glyph::Note, tr!("No File Open"));
    }
    let notes: Vec<NoteRow<'_>> = note_rows(app)
        .into_iter()
        .filter(|note| level == ReadLevel::Project || Some(note.rel) == open)
        .collect();
    if notes.is_empty() {
        return record_empty(head, Glyph::Note, tr!("No Notes"));
    }
    let words = search_words(&app.proj.notes_query);
    let found: Vec<NoteRow<'_>> = notes
        .into_iter()
        .filter(|note| note_found(note, &words))
        .collect();
    if found.is_empty() {
        return record_empty(head, Glyph::Search, tr!("No Matches"));
    }
    // What a row's first line has beside its number and its pencil and ×,
    // inside the list's inset: cut to it with an ellipsis — clipped, a
    // narrow panel ended it mid-letter.
    let room = (app.sidebar_width
        - 2.0 * SIDE_PAD
        - 2.0 * NOTE_ROW_PAD
        - NOTE_LINE_W
        - NOTE_LINE_GAP
        - 2.0 * (2.0 + REMOVE_SIDE)
        - 2.0)
        .max(0.0);
    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    let mut last_rel: Option<&str> = None;
    for note in found {
        // The project's, each file's under its name; the open file's need
        // none over them.
        if level == ReadLevel::Project && last_rel != Some(note.rel) {
            last_rel = Some(note.rel);
            rows.push(group_header(note.rel));
        }
        rows.push(note_row(note, room));
    }
    column![
        head,
        scrollable(
            Column::with_children(rows)
                .width(Fill)
                .padding([0.0, SIDE_PAD])
        )
        .direction(thin_scroll())
        .style(theme::overlay_scrollbar)
        .height(Fill)
    ]
    .into()
}

/// A note's row: its line and what is there — the symbol's name, or the
/// line as it read — with its pencil and × at that line's end, over what
/// the reader wrote, which has the row's whole width under them (beside
/// them, a note of two lines was wrapped into four). The whole row is one
/// full-width button, which opens the place; its pencil and × are inner
/// buttons that take their own presses, so the row lights from edge to
/// edge. Each icon says what it does where the pointer rests, and is said
/// by the place it is done to ("Remove: …").
fn note_row<'a>(note: NoteRow<'a>, room: f32) -> Element<'a, Message> {
    use crate::app::NoteAt;
    let NoteRow {
        rel,
        line,
        at,
        what,
        text: words,
    } = note;
    let place = match &at {
        NoteAt::Symbol(_) => what.to_string(),
        NoteAt::Line(line) => format!("{rel} {line}"),
    };
    let number = container(
        text(line.map(|line| line.to_string()).unwrap_or_default())
            .size(ts::SMALL)
            .color(theme::dim())
            .wrapping(Wrapping::None),
    )
    .width(NOTE_LINE_W)
    .align_x(iced::Right);
    let cut = |said: &str| super::steady::cut(said, room, ts::BODY, crate::fonts::UI);
    let there: Element<'a, Message> = match &at {
        // A symbol no longer in its file is marked on its name, the reason
        // where the pointer rests: "symbol not found" in the warning colour
        // beside it was a sentence of the app's in every such row.
        NoteAt::Symbol(_) if line.is_none() => super::toolbar::tip_at(
            text(cut(what))
                .size(ts::BODY)
                .color(theme::warning())
                .wrapping(Wrapping::None),
            tr!("Symbol not found"),
            None,
            tooltip::Position::Bottom,
        ),
        NoteAt::Symbol(_) => text(cut(what))
            .size(ts::BODY)
            .wrapping(Wrapping::None)
            .into(),
        NoteAt::Line(_) => {
            // A blank line says so: its row showed its number and nothing
            // else.
            let read = crate::highlight::line_in_order(what);
            if read.trim().is_empty() {
                text(tr!("(blank line)"))
                    .size(ts::BODY)
                    .color(theme::dim())
                    .wrapping(Wrapping::None)
                    .into()
            } else {
                text(cut(read.trim()))
                    .size(ts::BODY)
                    .wrapping(Wrapping::None)
                    .into()
            }
        }
    };
    let (jump, edit, remove) = match at {
        NoteAt::Symbol(symbol) => (
            Message::Reading(ReadingMsg::NoteJump {
                rel: rel.to_string(),
                symbol: symbol.clone(),
            }),
            Message::Reading(ReadingMsg::NoteEditStart {
                rel: rel.to_string(),
                symbol: symbol.clone(),
            }),
            Message::Reading(ReadingMsg::NoteRemove {
                rel: rel.to_string(),
                symbol,
            }),
        ),
        NoteAt::Line(line) => (
            Message::Editor(EditorMsg::OpenRel {
                rel: rel.to_string(),
                line: Some(line),
            }),
            Message::Reading(ReadingMsg::LineNoteEdit(rel.to_string(), line)),
            Message::Reading(ReadingMsg::LineNoteRemove {
                rel: rel.to_string(),
                line,
            }),
        ),
    };
    let pencil = super::chrome::beside_remove(
        Glyph::Edit,
        if words.is_empty() {
            tr!("Add a Note")
        } else {
            tr!("Edit Note")
        },
        Some(super::heard::said_to_with(
            tr!("Edit Note"),
            || place.clone(),
            edit,
        )),
    );
    let close = super::chrome::remove_button(
        tr!("Remove Note"),
        super::heard::said_to_with(tr!("Remove"), || place.clone(), remove),
    );
    let top = row![
        number,
        // The row's own spacing on both sides of it.
        space().width(NOTE_LINE_GAP - 2.0 * 2.0),
        container(there).clip(true).width(Fill),
        pencil,
        close,
    ]
    .spacing(2)
    .align_y(iced::Center)
    .width(Fill);
    // What was written, wrapped under the place it is about. (A line an
    // earlier Clew bookmarked with nothing written has none: its pencil
    // adds one, its × takes the line off the list.)
    let main: Element<'a, Message> = if words.is_empty() {
        top.into()
    } else {
        column![
            top,
            container(
                text(words)
                    .size(ts::SMALL)
                    .color(theme::fg_muted())
                    .wrapping(Wrapping::Word)
            )
            .padding(Padding {
                top: 0.0,
                right: 4.0,
                bottom: 3.0,
                left: NOTE_LINE_W + NOTE_LINE_GAP
            }),
        ]
        .width(Fill)
        .into()
    };
    button(main)
        .style(theme::list_row(false))
        .width(Fill)
        .padding([1.0, NOTE_ROW_PAD])
        .on_press(super::heard::row(|| place.clone(), jump))
        .into()
}

/// How many are ticked as understood, of how many — a file's, or the
/// project's — at the end of its heading, with what it counts said where
/// the pointer rests: the circle beside each name was never explained.
/// Its words end where the rows' counts do.
fn ticked_count<'a>(ticked: crate::app::Ticked) -> Element<'a, Message> {
    super::chrome::level_text(ticked_words(ticked), ts::SMALL)
        .color(theme::fg_muted())
        .wrapping(Wrapping::None)
        .into()
}

/// "3/14": what is ticked, of what there is.
fn ticked_words(ticked: crate::app::Ticked) -> String {
    format!(
        "{}/{}",
        super::statusbar::thousands(ticked.done),
        super::statusbar::thousands(ticked.total)
    )
}

/// The room between the Progress view's bar and its count, and under them.
const PROGRESS_LINE_GAP: f32 = 8.0;
const PROGRESS_LINE_UNDER: f32 = 6.0;
/// How thick its bar is: the status bar's, for Explain All.
const PROGRESS_BAR_GIRTH: f32 = 4.0;

/// How far, as a line under the view's head: a bar filled to what is
/// ticked, from where the rows' marks begin, and the count at its end,
/// where the rows' counts end. The count stood at the end of a heading —
/// "IN THIS FILE", "PROJECT" — which the switch says now. Nothing to tick,
/// no line.
fn progress_line<'a>(app: &App, ticked: crate::app::Ticked) -> Element<'a, Message> {
    if ticked.total == 0 {
        return slot();
    }
    let right = SIDE_TEXT_X + 4.0;
    let count = super::steady::width_of(&ticked_words(ticked), ts::SMALL, crate::fonts::UI);
    let length = (app.sidebar_width - SIDE_TEXT_X - right - PROGRESS_LINE_GAP - count).max(0.0);
    container(
        row![
            super::meter::eased_bar(
                ticked.done as f32 / ticked.total as f32,
                length,
                PROGRESS_BAR_GIRTH,
                theme::progress,
                super::meter::PROGRESS,
            ),
            ticked_count(ticked),
        ]
        .spacing(PROGRESS_LINE_GAP)
        .align_y(iced::Center),
    )
    .padding(Padding {
        top: 0.0,
        right,
        bottom: PROGRESS_LINE_UNDER,
        left: SIDE_TEXT_X,
    })
    .into()
}

/// The Progress view: how far the reader is. The open file's outline —
/// each function, class and type with its circle to tick once understood —
/// or every file's, one under another; over either, a search, the switch
/// between the two, which of them show — all, those to tick, those ticked
/// — and how many are ticked of how many. A view of its own: the ticks
/// were the top half of "Your notes", a symbol ticked was listed among the
/// notes as one with nothing written, and how far the reader was showed
/// for the open file alone. (The project's level listed only the files
/// begun, each with its count: with nothing ticked it listed nothing, and
/// what there was to tick showed for the open file alone.)
pub(crate) fn progress_tab(app: &App) -> Element<'_, Message> {
    use crate::{ReadFilter, ReadLevel};
    // No project: nothing to be through.
    if app.proj.project.is_none() {
        return empty_state(Glyph::ListChecks, tr!("No Progress"), "", None);
    }
    let level = app.proj.progress_level;
    let filter = app.proj.progress_filter;
    let only = |name: &str, which: ReadFilter| {
        (
            name.to_string(),
            filter == which,
            Message::Reading(ReadingMsg::ProgressFilter(which)),
        )
    };
    let head = record_head(
        search_box(
            tr!("Search Symbols"),
            &app.proj.progress_query,
            Some(super::progress_search_id()),
            |query| Message::Reading(ReadingMsg::ProgressSearch(query)),
            None,
            Message::Reading(ReadingMsg::ProgressSearch(String::new())),
            None,
        ),
        level,
        |level| Message::Reading(ReadingMsg::ProgressLevel(level)),
        Some(super::form::segmented_across([
            only(tr!("All"), ReadFilter::All),
            only(tr!("Todo"), ReadFilter::ToDo),
            only(tr!("Done"), ReadFilter::Done),
        ])),
    );
    match level {
        ReadLevel::File => {
            let Some(v) = app.active_viewer() else {
                return record_empty(head, Glyph::Note, tr!("No File Open"));
            };
            column![
                head,
                progress_line(app, app.file_ticked(v)),
                container(outline_content(app)).height(Fill),
            ]
            .into()
        }
        ReadLevel::Project => {
            let words = search_words(&app.proj.progress_query);
            let progress = app.project_progress(&words, filter);
            let line = progress_line(app, progress.all);
            let list: Element<'_, Message> = if progress.all.total == 0 {
                // Nothing indexed that is read through.
                empty_state(Glyph::ListChecks, tr!("No Symbols"), "", None)
            } else if progress.sections.is_empty() {
                progress_none(filter, !words.is_empty())
            } else {
                progress_project(app, &progress)
            };
            column![head, line, list].into()
        }
    }
}

/// A Progress list with nothing in it, in the list's place: what the
/// search found none of, or what the filter leaves none of — all of it
/// ticked, or none of it.
pub(crate) fn progress_none<'a>(filter: crate::ReadFilter, searched: bool) -> Element<'a, Message> {
    use crate::ReadFilter;
    let (glyph, title) = match filter {
        ReadFilter::ToDo if !searched => (Glyph::CheckCircle, tr!("All Done")),
        ReadFilter::Done if !searched => (Glyph::ListChecks, tr!("Nothing Done")),
        _ => (Glyph::Search, tr!("No Matches")),
    };
    empty_state(glyph, title, "", None)
}

/// The room under a file's symbols in the Progress view's list of the
/// project, before the next file.
const PROGRESS_FILE_GAP: f32 = 6.0;

/// The project's files in the Progress view, each over its outline as the
/// open file's is shown: a file's row — its icon, its name, the folder it
/// is in, how far it is — which opens it, and under it its symbols, each
/// with its circle. Only the rows in view are built, and a window's height
/// past them each way: a project has thousands, and the view is made again
/// at every move of the pointer. Each row a tree row's height, so where it
/// stands is known without laying the rest out.
fn progress_project<'a>(
    app: &'a App,
    progress: &crate::app::ProjectProgress,
) -> Element<'a, Message> {
    use super::panes::{OutlineRow, outline_symbol_row};
    let outline = &progress.outline;
    let open = app.active_viewer().map(|v| v.rel.as_str());
    // As far past the view as the window is tall: the list is no taller,
    // and a list grown shorter under it — a tick, with only those to tick
    // listed — is still built where it then stands.
    let reach = app.window_height.max(TREE_ROW_H);
    let scroll = app.proj.progress_scroll.max(0.0);
    let (from, to) = (scroll - reach, scroll + 2.0 * reach);
    let mut rows: Vec<Element<'a, Message>> = Vec::new();
    // Where the rows built so far end: what is between two of them, not
    // built, keeps its room.
    let mut built_to = 0.0f32;
    let mut place = |top: f32, key: u64, row: Element<'a, Message>| {
        if top > built_to {
            rows.push(space().height(top - built_to).into());
        }
        // Begun afresh where its place comes to hold another row
        // (`fresh::fresh`): a press held on one is not the next one's.
        rows.push(super::fresh::fresh(key, row));
        built_to = top + TREE_ROW_H;
    };
    let mut top = 0.0f32;
    for section in &progress.sections {
        let listed = section.rows(outline);
        let tall = TREE_ROW_H * (1 + listed) as f32 + PROGRESS_FILE_GAP;
        if top + tall <= from {
            top += tall;
            continue;
        }
        if top >= to {
            top += tall;
            continue;
        }
        let file = &outline.files[section.file];
        let key = (section.file as u64) << 32;
        if top + TREE_ROW_H > from {
            place(
                top,
                key,
                progress_file_row(&file.rel, section.ticked, open == Some(file.rel.as_str())),
            );
        }
        let under = top + TREE_ROW_H;
        let first = (((from - under) / TREE_ROW_H).floor().max(0.0) as usize).min(listed);
        let last = (((to - under) / TREE_ROW_H).ceil().max(0.0) as usize).min(listed);
        for at in first..last {
            let index = match &section.shown {
                Some(shown) => shown[at] as usize,
                None => at,
            };
            let symbol = &file.symbols[index];
            let understood = symbol.read_through
                && crate::notes::find(&app.proj.notes, &file.rel, &symbol.key)
                    .is_some_and(|n| n.understood);
            place(
                under + TREE_ROW_H * at as f32,
                key | (index as u64 + 1),
                outline_symbol_row(OutlineRow {
                    name: std::borrow::Cow::Owned(symbol.name.clone()),
                    kind: &symbol.kind,
                    depth: symbol.depth,
                    read_through: symbol.read_through,
                    understood,
                    is_current: false,
                    tick: Message::Reading(ReadingMsg::NoteToggleUnderstood {
                        rel: file.rel.clone(),
                        symbol: symbol.key.clone(),
                    }),
                    press: Message::Editor(EditorMsg::OpenRel {
                        rel: file.rel.clone(),
                        line: Some(symbol.line),
                    }),
                    room: app.sidebar_width - 2.0 * SIDE_PAD,
                    under: Vec::new(),
                }),
            );
        }
        top += tall;
    }
    if top > built_to {
        rows.push(space().height(top - built_to).into());
    }
    scrollable(Column::with_children(rows).width(Fill).padding(Padding {
        top: 0.0,
        right: SIDE_PAD,
        bottom: 0.0,
        left: SIDE_PAD,
    }))
    .id(super::progress_list_id())
    .on_scroll(|v| Message::Reading(ReadingMsg::ProgressScrolled(v.absolute_offset().y)))
    .direction(thin_scroll())
    .style(theme::overlay_scrollbar)
    .height(Fill)
    .into()
}

/// A file's row in the Progress view's list of the project: as the Files
/// view's search finds a file — its icon, its name, the folder it is in —
/// with how far it is at its end. It opens the file.
fn progress_file_row<'a>(
    rel: &str,
    ticked: crate::app::Ticked,
    is_current: bool,
) -> Element<'a, Message> {
    let (folder, name) = rel.rsplit_once('/').unwrap_or(("", rel));
    let words = row![
        super::file_icon::file_icon(name, 14.0, theme::dim()),
        text(crate::highlight::in_order(name).into_owned())
            .size(ts::BASE)
            .color(if is_current {
                theme::fg_bright()
            } else {
                theme::fg()
            })
            .wrapping(Wrapping::None),
        text(crate::highlight::in_order(folder).into_owned())
            .size(ts::SMALL)
            .color(theme::dim())
            .wrapping(Wrapping::None),
    ]
    .spacing(6)
    .align_y(iced::Center);
    let count = text(ticked_words(ticked))
        .size(ts::SMALL)
        .color(theme::fg_muted())
        .wrapping(Wrapping::None);
    let rel = rel.to_string();
    let said = rel.clone();
    button(
        row![container(words).clip(true).width(Fill), count]
            .spacing(8)
            .height(Fill)
            .align_y(iced::Center),
    )
    .style(theme::tree_row(is_current, false))
    .width(Fill)
    .height(Length::Fixed(TREE_ROW_H))
    // Its icon over its symbols' circles, at the sidebar's line for words;
    // its count ending where the view's own does.
    .padding(Padding {
        top: 0.0,
        right: 8.0,
        bottom: 0.0,
        left: SIDE_TEXT_X - SIDE_PAD,
    })
    .on_press(super::heard::row(
        move || said,
        Message::Editor(EditorMsg::OpenRel { rel, line: None }),
    ))
    .into()
}

/// How far a sidebar view's boxes — fields, switches, rows' bands — stand
/// in from its edges: the views' switch above them, and the Files view's
/// filter and rows, do.
pub(crate) const SIDE_PAD: f32 = 10.0;
/// Where a sidebar view's words and marks begin: its title's icon, its
/// sections' names, and the first mark of a row in a band.
pub(crate) const SIDE_TEXT_X: f32 = 14.0;

/// A small filled dot marking a node of the reading trail, or a folder
/// holding a change.
fn trail_dot<'a>(color: iced::Color) -> Element<'a, Message> {
    container(space())
        .width(6)
        .height(6)
        .style(move |_: &iced::Theme| container::Style {
            background: Some(color.into()),
            border: iced::Border {
                radius: 3.0.into(),
                ..iced::Border::default()
            },
            ..container::Style::default()
        })
        .into()
}

/// The gap between Semantic search's field and its list: the Search
/// view's between its parts ([`search_tab`]).
const SEMANTIC_GAP: f32 = 6.0;
/// The room a found row keeps each side inside its lit ground: a Search
/// row's.
const FOUND_PAD: f32 = 8.0;
/// A found row's icon, and the gap between the parts of its line.
const FOUND_ICON: f32 = 12.0;
const FOUND_GAP: f32 = 6.0;
/// The least room a found row's place is said in: in less it is left out.
const FOUND_PLACE_MIN: f32 = 64.0;
/// How many lines of its note a found row shows, and their height.
const FOUND_NOTE_LINES: usize = 2;
const FOUND_NOTE_LINE: f32 = 1.3;

/// Semantic search: a question in plain words, asked of the index made
/// from the notes Explain All writes; what it finds listed best first, each
/// row opening its code. The field, and under it the list — or, in its
/// middle, what the view is waiting for or could not do. Nothing else: no
/// line says how much is indexed (the app's business, and nothing a reader
/// acts on — it stood there in small grey print over an empty view), a
/// search under way is said in the field, by a mark turning at its end,
/// and one that failed in the results' place. The index has no control
/// here: it keeps itself up to date with the notes
/// (`App::keep_embed_index`) — it had a button, worded for its first build
/// and an icon after it, for a step there was never a reason not to take.
pub(crate) fn semantic_tab(app: &App) -> Element<'_, Message> {
    // A build holds the index while it runs: what it took is what there
    // is, for as long.
    let n = app.proj.embed_index.entries.len().max(app.proj.embed_held);
    let building = app.proj.building_embeddings;
    let searching = app.proj.searching_semantic;
    let found = &app.proj.semantic_results;

    let input = text_input(tr!("Semantic Search"), &app.proj.semantic_query)
        .on_input(|v| Message::Semantic(SemanticMsg::QueryChanged(v)))
        .on_submit(Message::Semantic(SemanticMsg::Search));
    // A search under way: a mark turning inside the field, at its end,
    // for as long — "Searching…" came in as a line over the list and went,
    // moving every row, and then held a line of the view for itself.
    let head = side_field_marked(
        input,
        &app.proj.semantic_query,
        searching.then(|| super::meter::spinning(Glyph::Refresh, theme::accent(), 13.0)),
    );

    // With nothing listed, what is missing — as every empty view says it
    // (`empty_state`): a greyed button, a small link and a line in the
    // view's corner said it three ways.
    let nothing: Option<Element<'_, Message>> = if !app.embed_available {
        // (Over anything found before the model went, too: nothing can be
        // asked of it now.)
        // What in particular is missing, when it is more than "set one
        // up" (the model chosen, not yet downloaded): that alone under the
        // title, which says the rest.
        let said = if !app.embed_missing.is_empty()
            && app.embed_missing != tr!("Configure an embedding endpoint in Settings")
        {
            app.embed_missing.as_str()
        } else {
            ""
        };
        Some(empty_state(
            Glyph::FindMeaning,
            tr!("No Embedding Model"),
            said,
            Some((
                tr!("Set Up Semantic Search…"),
                Message::Settings(crate::SettingsMsg::OpenAt(crate::SettingsPage::Embeddings)),
            )),
        ))
    } else if !found.is_empty() {
        None
    } else if n == 0 && building {
        // (A search asked for meanwhile waits for the build: this is what
        // it waits for, and what the view goes on saying.)
        Some(loading_state(
            Glyph::FindMeaning,
            tr!("Building the Index…"),
        ))
    } else if n == 0 && app.proj.explain.running {
        // The pass under way builds the index as it ends: that is what
        // the view waits for, and there is nothing to press.
        Some(empty_state(
            Glyph::FindMeaning,
            tr!("Explaining the Project…"),
            "",
            None,
        ))
    } else if n == 0 && app.proj.explain.cache.is_empty() {
        Some(empty_state(
            Glyph::FindMeaning,
            tr!("Nothing Explained"),
            "",
            Some((tr!("Explain All"), super::toolbar::explain_all_message(app))),
        ))
    } else if n == 0 {
        // Notes and a model, and no index: its build failed — under the
        // title, only why — or has not been asked for yet.
        Some(match &app.proj.embed_build_error {
            Some(error) => empty_state(
                Glyph::FindMeaning,
                tr!("Could Not Build the Index"),
                error,
                None,
            ),
            None => empty_state(Glyph::FindMeaning, tr!("No Index"), "", None),
        })
    } else if let Some(error) = &app.proj.semantic_error {
        // The search failed: in the results' place, with only why under
        // the title. It was a red line under the field, over the results
        // of the search before it.
        Some(empty_state(
            Glyph::FindMeaning,
            tr!("Could Not Search"),
            error,
            None,
        ))
    } else if !searching && app.proj.semantic_ran.as_deref() == Some(app.proj.semantic_query.trim())
    {
        Some(empty_state(Glyph::Search, tr!("No Matches"), "", None))
    } else {
        None
    };
    // What a row has for its words, inside the view's room and its own.
    let room = (app.sidebar_width - 2.0 * SIDE_PAD - 2.0 * FOUND_PAD - 2.0).max(0.0);
    let rows: Vec<Element<'_, Message>> = found
        .iter()
        .map(|(node, score)| found_row(app, node, *score, room))
        .collect();

    // Inside the view's room on the right as well: only the list runs to
    // the sidebar's edge.
    fn pad<'a>(e: impl Into<Element<'a, Message>>) -> iced::widget::Container<'a, Message> {
        container(e).padding(iced::padding::right(SIDE_PAD))
    }
    let col = column![pad(head)].spacing(SEMANTIC_GAP);
    let body: Element<'_, Message> = match nothing {
        Some(nothing) => pad(nothing).height(Fill).into(),
        // What is found scrolls to the sidebar's own edge, its bar where
        // every view's is; inside the view's room, the bar lay on the end
        // of each row.
        None => scrollable(
            Column::with_children(rows)
                .spacing(2)
                .width(Fill)
                .padding(iced::padding::right(SIDE_PAD)),
        )
        .direction(thin_scroll())
        .style(theme::overlay_scrollbar)
        .height(Fill)
        .into(),
    };
    container(col.push(body).padding(Padding {
        top: 0.0,
        right: 0.0,
        bottom: 8.0,
        left: SIDE_PAD,
    }))
    .height(Fill)
    .into()
}

/// A row of what Semantic search found: what it is under its file's mark —
/// a function by its name, a file by its own — and where, as the Files
/// search's rows say them; how near it came, at the row's end; and under
/// them the note it was found by, in as many whole lines as a row has.
/// Its name was a link's blue, and as long as it was: a long one pushed
/// its score off the row, and its note stopped mid-word at 96 characters.
fn found_row<'a>(
    app: &'a App,
    node: &'a crate::explain::Node,
    score: f32,
    room: f32,
) -> Element<'a, Message> {
    use crate::explain::Node;
    let ui = crate::fonts::UI;
    // What it is called aloud, and by a voice: its name, and its file.
    let (label, name, place, mark): (String, String, String, Element<'a, Message>) = match node {
        Node::Function { file, name, .. } | Node::Type { file, name, .. } => {
            let rel = rel_of(app, file);
            let own = rel.rsplit('/').next().unwrap_or(&rel).to_string();
            // A function as the reading trail says one: "total()".
            let said = match node {
                Node::Function { .. } => crate::app::explain::called_said(file, name),
                _ => name.clone(),
            };
            (
                tr!("{name} in {file}", name = name, file = rel),
                said,
                rel.clone(),
                super::file_icon::file_icon(&own, FOUND_ICON, theme::dim()),
            )
        }
        Node::File(p) | Node::Folder(p) => {
            let rel = rel_of(app, p);
            let (folder, own) = rel.rsplit_once('/').unwrap_or(("", &rel));
            let mark = match node {
                Node::Folder(_) => glyph::icon(Glyph::Folder, theme::fg_muted(), FOUND_ICON),
                _ => super::file_icon::file_icon(own, FOUND_ICON, theme::dim()),
            };
            (rel.clone(), own.to_string(), folder.to_string(), mark)
        }
    };
    let score = tr!(
        "{percent}%",
        percent = crate::i18n::decimal(f64::from(score) * 100.0, 0)
    );
    // The name first, cut where the line ends; where it is in what room
    // the name leaves, its middle let go — or not at all, in next to none.
    let words =
        (room - FOUND_ICON - 2.0 * FOUND_GAP - super::steady::width_of(&score, ts::CAPTION, ui))
            .max(0.0);
    let name = super::steady::cut(&name, words, ts::BODY, ui);
    let left = words - super::steady::width_of(&name, ts::BODY, ui) - FOUND_GAP;
    // (A folder cut to a few letters each side of an ellipsis says
    // nothing: ".gith…lows".)
    let place = if left >= FOUND_PLACE_MIN {
        super::steady::cut_middle(&place, left, ts::SMALL)
    } else {
        String::new()
    };
    let mut words = row![
        container(mark).width(FOUND_ICON),
        text(crate::highlight::in_order(&name).into_owned())
            .size(ts::BODY)
            .color(theme::fg())
            .wrapping(Wrapping::None),
    ]
    .spacing(FOUND_GAP)
    .align_y(iced::Center);
    if !place.is_empty() {
        words = words.push(
            text(crate::highlight::in_order(&place).into_owned())
                .size(ts::SMALL)
                .color(theme::dim())
                .wrapping(Wrapping::None),
        );
    }
    // The score in a place of its own at the row's end, whatever stands
    // before it: every row's ends where the others' do.
    let line = row![
        container(words).width(Fill).clip(true),
        text(score)
            .size(ts::CAPTION)
            .color(theme::dim())
            .wrapping(Wrapping::None),
    ]
    .spacing(FOUND_GAP)
    .align_y(iced::Center);
    let mut col = column![line].spacing(2);
    let note = app
        .proj
        .explain
        .cache
        .get(node)
        .map(crate::app::shown_summary)
        .unwrap_or_default();
    if !note.trim().is_empty() {
        // Under the name, clear of the mark.
        let inset = FOUND_ICON + FOUND_GAP;
        let note = super::steady::cut_lines(
            note.trim(),
            (room - inset).max(0.0),
            FOUND_NOTE_LINES,
            ts::CAPTION,
            FOUND_NOTE_LINE,
            ui,
        );
        col = col.push(
            container(
                text(note)
                    .size(ts::CAPTION)
                    .line_height(FOUND_NOTE_LINE)
                    .color(theme::dim())
                    .wrapping(Wrapping::WordOrGlyph),
            )
            .padding(iced::padding::left(inset)),
        );
    }
    button(col)
        .style(theme::list_row(false))
        .width(Fill)
        .padding([5.0, FOUND_PAD])
        .on_press(super::heard::row(
            || label.clone(),
            Message::Semantic(SemanticMsg::OpenNode(node.clone())),
        ))
        .into()
}

/// A clickable chip for a retrieved source node — jumps to the code on press,
/// showing the similarity score when it came from the ranked retrieval.
/// A chip naming what grounded an answer, opening it. Its name only: a
/// score beside it ("87%") read as a grade of the answer.
pub(crate) fn source_chip<'a>(node: &crate::explain::Node) -> Element<'a, Message> {
    use crate::explain::Node;
    let label = match node {
        Node::Function { name, .. } | Node::Type { name, .. } => name.clone(),
        Node::File(p) | Node::Folder(p) => p
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("?")
            .to_string(),
    };
    button(text(label).size(ts::CAPTION).color(theme::dim()))
        .style(theme::toolbar_button)
        .padding([1, 6])
        .on_press(Message::Semantic(SemanticMsg::OpenNode(node.clone())))
        .into()
}

/// A sidebar view's search ([`search_box`]): the search mark, the field,
/// and — once there is something in it — a × that empties it; Escape in it
/// does too (`escaped`). The Files view's. At the sidebar's line for boxes,
/// with the room under it the views keep before their lists.
pub(crate) fn search_field<'a>(
    placeholder: &'a str,
    value: &'a str,
    id: Option<iced::widget::Id>,
    on_input: fn(String) -> Message,
    on_submit: Option<Message>,
    escaped: Message,
    down: Option<Message>,
) -> Element<'a, Message> {
    container(search_box(
        placeholder,
        value,
        id,
        on_input,
        on_submit,
        escaped,
        down,
    ))
    .padding(Padding {
        top: 0.0,
        right: SIDE_PAD,
        bottom: SIDEBAR_GAP,
        left: SIDE_PAD,
    })
    .into()
}

/// A sidebar view's field, set as its search is ([`search_box`]): what is
/// typed at the inputs' size, in the chrome's well [`FILTER_H`] tall, its
/// edge lit while it holds something and while it has the keyboard. The
/// Walkthroughs', Search's and Semantic search's fields were each of a
/// height and a size of their own, beside a search of another again.
fn side_field<'a>(
    input: iced::widget::TextInput<'a, Message>,
    value: &str,
) -> Element<'a, Message> {
    side_field_holding(
        ts::field_in(
            input.style(theme::bare_input),
            FILTER_H - 2.0,
            ts::INTER,
            FIELD_SIZE,
        ),
        value,
    )
}

/// [`side_field`] with room at its end, inside the well, for a `mark` that
/// comes and goes — work under way on what was typed, turning there. The
/// field is first in a row with or without it, so that it keeps the
/// keyboard and its caret as the mark comes: what is typed gives the mark
/// its room, and nothing under the field moves.
fn side_field_marked<'a>(
    input: iced::widget::TextInput<'a, Message>,
    value: &str,
    mark: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let mut inside = row![ts::field_in(
        input.style(theme::bare_input),
        FILTER_H - 2.0,
        ts::INTER,
        FIELD_SIZE,
    )]
    .spacing(8)
    .height(Fill)
    .align_y(iced::Center);
    if let Some(mark) = mark {
        inside = inside.push(mark);
    }
    side_field_holding(inside.into(), value)
}

/// The well of a [`side_field`], round what it holds.
fn side_field_holding<'a>(inside: Element<'a, Message>, value: &str) -> Element<'a, Message> {
    let field = container(inside)
        .height(Length::Fixed(FILTER_H))
        // The design's 10 inside its 1 px border, as the filter's.
        .padding([1, 11])
        .style(theme::field(!value.is_empty()));
    // Its edge lit while it has the keyboard, as the filter's is; Escape
    // in it does what it did, nothing more.
    super::escape_clears::EscapeClears::new(field, Message::Noop)
        .ringed(9.0)
        .into()
}

/// A list's search — the Files view's, the Glossary's, History's, the API
/// docs', the shortcuts' — with no room round it, for a row that sets it
/// beside something of its own: Search's mark, the field, and — once there
/// is something in it — a × that empties it; Escape in it does too
/// (`escaped`). Every such field is this one: a list narrowed as it is
/// typed in was a "filter" under three bars, and each was read as a search
/// that had the wrong mark.
pub(crate) fn search_box<'a>(
    placeholder: &'a str,
    value: &'a str,
    id: Option<iced::widget::Id>,
    on_input: impl Fn(String) -> Message + 'a,
    on_submit: Option<Message>,
    escaped: Message,
    down: Option<Message>,
) -> Element<'a, Message> {
    search_well(placeholder, value, id, on_input, on_submit, escaped)
        .on_down(down)
        .into()
}

/// How wide a [`search_box`] is that says `placeholder` whole.
pub(crate) fn search_width(placeholder: &str) -> f32 {
    // As the field sets them: in its own spacing, inside its own edges.
    let face = crate::fonts::in_control(crate::fonts::UI);
    let words = super::steady::width_of(placeholder, FIELD_SIZE, face);
    (2.0 * (11.0 + ts::FIELD_INSET) + 13.0 + 8.0 + words).ceil() + 1.0
}

/// [`search_box`], for what is done with the arrows to be said of it.
pub(crate) fn search_well<'a>(
    placeholder: &'a str,
    value: &'a str,
    id: Option<iced::widget::Id>,
    on_input: impl Fn(String) -> Message + 'a,
    on_submit: Option<Message>,
    escaped: Message,
) -> super::escape_clears::EscapeClears<'a, Message> {
    let emptied = on_input(String::new());
    let mut input = text_input(placeholder, value)
        .on_input(on_input)
        .style(theme::bare_input);
    if let Some(id) = id {
        input = input.id(id);
    }
    if let Some(submit) = on_submit {
        input = input.on_submit(submit);
    }
    let mut field = row![
        glyph::icon(Glyph::Search, theme::dim(), 13.0),
        ts::field_in(input, FILTER_H - 2.0, ts::INTER, FIELD_SIZE),
    ]
    .spacing(8)
    .height(Fill)
    .align_y(iced::Center);
    if !value.is_empty() {
        field = field.push(super::chrome::remove_button(tr!("Clear Search"), emptied));
    }
    super::escape_clears::EscapeClears::new(
        container(field)
            .height(Length::Fixed(FILTER_H))
            // The design's 10 inside its 1 px border, which here
            // takes no room of its own.
            .padding([1, 11])
            .style(theme::field(!value.is_empty())),
        escaped,
    )
    .ringed(9.0)
}
