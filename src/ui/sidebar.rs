//! Left sidebar and its tabs (files/search/trail/marks/notes/semantic/walk).

use super::*;
// Explicit macro imports shadow the glob from `super`, disambiguating
// iced's column!/row! from the prelude macros of the same name.
use iced::widget::{column, row};

/// The sidebar tabs in strip order — the one source of truth for both rendering
/// the strip and computing which one to scroll into view (`reveal_sidebar_tab`).
pub(crate) const SIDEBAR_TABS: [(&str, SidebarTab); 12] = [
    ("FILES", SidebarTab::Files),
    ("SEARCH", SidebarTab::Search),
    ("FIND", SidebarTab::Semantic),
    ("WALK", SidebarTab::Walk),
    ("MARKS", SidebarTab::Marks),
    ("TRAIL", SidebarTab::Trail),
    ("HISTORY", SidebarTab::History),
    ("CALLS", SidebarTab::Calls),
    ("FLOW", SidebarTab::Flow),
    ("IMPORTS", SidebarTab::Imports),
    ("NOTES", SidebarTab::Notes),
    ("DOCS", SidebarTab::Docs),
];

/// How many of [`SIDEBAR_TABS`] stand on the strip itself: the reader's
/// everyday views, walkthroughs among them. The rest open from what shows
/// them — a function's calls, tracing a value, the import graph, a symbol's
/// docs — from the overflow, and from the command palette, each under a
/// title of its own.
pub(crate) const STRIP_VIEWS: usize = 6;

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
        SidebarTab::Search => Glyph::TextSearch,
        SidebarTab::Semantic => Glyph::FindMeaning,
        SidebarTab::Marks => Glyph::Bookmark,
        SidebarTab::Trail => Glyph::Route,
        SidebarTab::Calls => Glyph::Network,
        SidebarTab::Flow => Glyph::Flow,
        SidebarTab::Imports => Glyph::ImportGraph,
        SidebarTab::Walk => Glyph::Compass,
        SidebarTab::Notes => Glyph::Note,
        SidebarTab::Docs => Glyph::Book,
        SidebarTab::History => Glyph::Branch,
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
        SidebarTab::Search => tr!("Search text"),
        SidebarTab::Semantic => tr!("Find by meaning"),
        SidebarTab::Marks => tr!("Bookmarks"),
        SidebarTab::Trail => tr!("Reading trail"),
        SidebarTab::Calls => tr!("Call hierarchy"),
        SidebarTab::Flow => tr!("Value flow"),
        SidebarTab::Imports => tr!("Imports"),
        SidebarTab::Walk => tr!("Walkthroughs"),
        SidebarTab::Notes => tr!("Your notes"),
        SidebarTab::Docs => tr!("API docs"),
        SidebarTab::History => tr!("History"),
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
    // A view not on the strip, opened by what shows it or from the ⋯.
    let elsewhere = SIDEBAR_TABS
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
    let more = tip_at(
        button(
            container(glyph::icon(
                Glyph::More,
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
            tr!("More views"),
            Message::Window(WindowMsg::ToggleViewsMenu),
        )),
        tr!("More views"),
        None,
        tooltip::Position::Bottom,
    );
    let tabs = container(tabs_row.push(more))
        .padding(2)
        .style(theme::trough);
    // A view not on the strip, opened by what shows it, is named over it:
    // the ⋯ it was chosen from, raised, does not say which it is. Left as
    // the views on the strip are, by choosing another there — a × beside
    // its name, "back to the files", read as closing something, and was a
    // way out the other views do not have.
    let titled: Element<'_, Message> = if elsewhere {
        container(
            row![
                glyph::icon(tab_glyph(app.sidebar), theme::fg_muted(), 14.0),
                text(tab_name(app.sidebar))
                    .size(ts::BASE)
                    .font(crate::fonts::UI_SEMIBOLD)
                    .color(theme::fg()),
            ]
            .spacing(8)
            .align_y(iced::Center),
        )
        .padding(Padding {
            top: 0.0,
            right: SIDE_PAD,
            bottom: SIDEBAR_GAP,
            left: SIDE_TEXT_X,
        })
        .into()
    } else {
        slot()
    };

    // The Files view narrows to what its filter matches. Escape in the
    // field, or its ×, empties it: it stayed filled however often Escape
    // was pressed, and only deleting every letter brought the tree back.
    let filter: Element<'_, Message> =
        if app.sidebar == SidebarTab::Files && app.proj.project.is_some() {
            filter_field(
                tr!("Filter files"),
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
        SidebarTab::Search => search_tab(app),
        SidebarTab::Semantic => semantic_tab(app),
        SidebarTab::Marks => marks_tab(app),
        SidebarTab::Trail => trail_tab(app),
        SidebarTab::Calls => calls_tab(app),
        SidebarTab::Flow => flow_tab(app),
        SidebarTab::Imports => imports_tab(app),
        SidebarTab::Walk => walk_tab(app),
        SidebarTab::Notes => notes_tab(app),
        SidebarTab::Docs => docs_tab(app),
        SidebarTab::History => super::history::history_tab(app),
    };

    // Each tab's own widgets: tabs of one shape (a list in a scrollable)
    // were handed each other's scroll offset as one replaced another.
    container(column![
        container(tabs).padding(Padding {
            top: 2.0,
            right: 10.0,
            bottom: SIDEBAR_GAP,
            left: 10.0,
        }),
        titled,
        filter,
        crate::ui::fresh::fresh_for(&app.sidebar, content)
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
    // A quick action to review the current branch/PR changes as a narrated tour.
    // Where to start reading: the guide, opened when there is one, else
    // written.
    let guide = crate::walkthrough::GUIDE_SCOPE;
    let has_guide = app.proj.walk.library.iter().any(|w| w.scope == guide);
    let guide_msg = if has_guide {
        Message::Walk(WalkMsg::Open(guide.to_string()))
    } else {
        Message::Walk(WalkMsg::Generate(guide.to_string()))
    };
    let mut actions = column![
        walk_action(
            Glyph::Compass,
            tr!("Where to start reading").to_string(),
            None,
            tr!("The AI writes a tour of where to start, what to read next, and where to end"),
            (app.proj.walk.generating.as_deref() != Some(guide)).then_some(guide_msg),
            !has_guide,
        ),
        // What it reviews is what its tour is then called: a branch's
        // changes, or the last commit where the branch has none — said
        // "Review branch changes", it made "Review changes (last commit)".
        walk_action(
            Glyph::Diff,
            tr!("Review changes").to_string(),
            None,
            tr!("The AI writes a tour of this branch's changes, or of the last commit when there are none"),
            Some(Message::Walk(WalkMsg::GenerateDiff)),
            true,
        ),
    ]
    .spacing(4);
    // The last debug run, once it stopped somewhere: a tour of the path it
    // actually took.
    if !app.debug.trace.is_empty() {
        actions = actions.push(walk_action(
            Glyph::Play,
            trn!(
                "Walk the last run (1 stop)",
                "Walk the last run ({n} stops)",
                app.debug.trace.len()
            )
            .to_string(),
            Some(tr!("Walk the last run").to_string()),
            tr!("The AI writes a tour of the path the last run took"),
            Some(Message::Walk(WalkMsg::GenerateTrace)),
            true,
        ));
    }
    let review = container(actions).padding(Padding {
        top: 0.0,
        right: SIDE_PAD,
        bottom: 6.0,
        left: SIDE_PAD,
    });

    // The library list is always shown under the input; selecting a tour expands
    // its steps inline (accordion) and its narration into the bottom pane — no
    // separate "back to library" navigation. Generation is shown per-row, so the
    // rest of the library stays usable while a tour is being built.
    let Some(wt) = app.proj.walk.open_tour() else {
        return column![header, review, hairline(), walk_library(app)]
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
    column![header, review, hairline(), lower]
        .height(Fill)
        .into()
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
        Some(program) => tr!("Debug run of {program}", program = program),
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

/// A human label for a walkthrough's scope: the whole codebase, a change review,
/// a debug run, or the user's feature prompt — each named as the action
/// that makes it is, in the language spoken now.
pub(crate) fn scope_label(scope: &str) -> String {
    if scope.is_empty() {
        tr!("Whole codebase").to_string()
    } else if scope == crate::walkthrough::GUIDE_SCOPE {
        // As its action says: "Reading guide" under "Where to start
        // reading" read as another thing.
        tr!("Where to start reading").to_string()
    } else if let Some(rest) = scope.strip_prefix("@trace") {
        match rest.trim() {
            "" => tr!("Debug run").to_string(),
            program => tr!("Debug run ({program})", program = program),
        }
    } else if let Some(rest) = scope.strip_prefix("@diff") {
        match rest.trim() {
            // The review on its way, before its branch is known: titled
            // "Change review (changes)", it said "changes" twice.
            // Named as the button that makes it: "Change review" under
            // "Review changes" read as another thing.
            _ if scope == crate::app::DIFF_SCOPE_PENDING => tr!("Review changes").to_string(),
            "" => tr!("Review changes").to_string(),
            // What it was against, as git's side wrote it in English:
            // said in the language spoken now.
            "last commit" => tr!("Review changes (last commit)").to_string(),
            label => match label.strip_prefix("vs ") {
                Some(base) => tr!("Review changes (vs {base})", base = base),
                None => tr!("Review changes ({label})", label = label),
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
        tr!("Search walkthroughs")
    } else {
        tr!("A feature")
    };
    let mut input = text_input(placeholder, &app.walk_ui.input)
        .on_input(|v| Message::Walk(WalkMsg::InputChanged(v)));
    if !is_search {
        // Enter submits the same way the Generate button does ("" = whole codebase).
        input = input.on_submit(Message::Walk(WalkMsg::Generate(app.walk_ui.input.clone())));
    }
    let mut field = row![side_field(input, &app.walk_ui.input, placeholder)]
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
            || wt.scope.to_lowercase().contains(&query)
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
        return empty_state(Glyph::Compass, tr!("No Walkthroughs Yet"), "", None);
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
            tr!("Stop generating it"),
            super::heard::said_to(tr!("Stop"), &label, Message::Walk(WalkMsg::Cancel)),
        );
        list = list.push(
            container(
                row![
                    column![
                        text(label).size(ts::BODY).color(theme::fg()),
                        text(tr!("Generating…"))
                            .size(ts::CAPTION)
                            .color(theme::accent()),
                    ]
                    .spacing(1)
                    .width(Fill),
                    stop,
                ]
                .spacing(4)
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
            tr!("Try again"),
            super::heard::said_to(
                tr!("Try again"),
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
        let (subtitle, sub_color) = if busy {
            (tr!("Generating…").to_string(), theme::accent())
        } else if let Some(why) = failed_here {
            (
                tr!(
                    "Couldn't regenerate it: {reason}",
                    reason = crate::app::tasks::ai_reason(why)
                ),
                theme::danger(),
            )
        } else {
            (walk_subtitle(wt), theme::dim())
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
            right: if busy {
                WALK_CONTROLS_PAD + REMOVE_SIDE + 8.0
            } else {
                WALK_CONTROLS_PAD + 2.0 * REMOVE_SIDE + 2.0 + 8.0
            },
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
            super::chrome::remove_button(
                tr!("Stop generating it"),
                super::heard::said_to_with(
                    tr!("Stop"),
                    || walk_title(wt),
                    Message::Walk(WalkMsg::Cancel),
                ),
            )
        } else {
            // A debug run's tour is made again only from the run it records.
            let again = app.can_regenerate(&wt.scope);
            let regenerate = super::chrome::row_action(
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
                    tr!("Regenerate with AI (one AI call)")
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
                    tr!("Delete this walkthrough"),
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
            // and 3, under "Walk the last run (4 stops)".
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
            // A walkthrough that forks and joins: drawn as the graph it
            // is, each way in its lane, the stop being walked lit.
            if crate::walkthrough::is_graph(wt) {
                list = list.push(container(super::walkgraph::walk_graph(wt, cur)).padding(
                    Padding {
                        top: 0.0,
                        right: 8.0,
                        bottom: 4.0,
                        left: 0.0,
                    },
                ));
                continue;
            }
            // A reading guide is a tree: each step under the one it is read
            // from, by its depth, with a branch mark where a tour numbers it.
            let tree = crate::walkthrough::is_guide(wt);
            for (si, step) in wt.steps.iter().enumerate() {
                let is_cur = cur == Some(si);
                let (mark, indent) = if tree {
                    let mark = if step.depth == 0 {
                        "\u{25C9}"
                    } else {
                        "\u{2514}"
                    };
                    (mark.to_string(), 14.0 * step.depth as f32)
                } else {
                    (format!("{}", si + 1), 0.0)
                };
                list = list.push(
                    button(
                        row![
                            text(mark).size(ts::CAPTION).color(theme::dim()).width(18),
                            text(step_title(step)).size(ts::BODY).color(if is_cur {
                                theme::fg()
                            } else {
                                theme::dim()
                            }),
                        ]
                        .spacing(6)
                        .align_y(iced::Center),
                    )
                    .style(theme::list_row(is_cur))
                    .width(Fill)
                    .padding(Padding {
                        top: 4.0,
                        right: 8.0,
                        bottom: 4.0,
                        left: 22.0 + indent,
                    })
                    .on_press(super::heard::row(
                        || step_title(step),
                        Message::Walk(WalkMsg::Goto {
                            scope: wt.scope.clone(),
                            step: si,
                        }),
                    )),
                );
            }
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

/// The room the walk's nav row keeps besides its file and its count: its
/// padding, the ‹, › and × buttons and the gaps between the five.
const NAV_FIXED_W: f32 = 16.0 + 3.0 * super::chrome::REMOVE_SIDE + 5.0 * 6.0 + 6.0;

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
    let count_w = super::steady::width_of(&format!("{n}/{n}"), ts::SMALL, crate::fonts::UI);
    let room = width - NAV_FIXED_W - count_w;
    let nav = row![
        text(super::steady::elide_start(
            &step.file,
            ts::CAPTION,
            crate::fonts::UI,
            room.max(0.0),
        ))
        .size(ts::CAPTION)
        .color(theme::accent())
        .wrapping(iced::widget::text::Wrapping::None)
        .width(Fill),
        // Named where the pointer rests, and nothing to press at either
        // end: at "1/1" both stayed lit, and did nothing. Drawn as the
        // chevrons they are, in the square of a row's other icons: typed
        // as "‹" and "›" they stood a size over the words beside them.
        super::chrome::row_action(
            Glyph::ChevronLeft,
            tr!("Previous step"),
            (cur > 0).then_some(Message::Walk(WalkMsg::Step(-1))),
        ),
        // As wide as it reads at the last step: the ‹ before it moved as
        // the count gained a digit, under the pointer stepping through.
        {
            let said = format!("{}/{}", cur + 1, n);
            super::steady::slot(
                text(said.clone()).size(ts::SMALL).color(theme::dim()),
                &said,
                &[&format!("{n}/{n}")],
                ts::SMALL,
            )
        },
        super::chrome::row_action(
            Glyph::ChevronRight,
            tr!("Next step"),
            (cur + 1 < n).then_some(Message::Walk(WalkMsg::Step(1))),
        ),
        // The tour put away, back to the list of them: only a second
        // click on its row in the list did that.
        super::chrome::remove_button(tr!("Close"), Message::Walk(WalkMsg::Back)),
    ]
    .spacing(6)
    .align_y(iced::Center)
    .padding([4, 8]);

    // Where the step landed when that is not where it meant to (its symbol
    // is missing): kept with the step, in a slot that is always present so
    // the narration's scroll state survives the note coming and going.
    let note: Element<'_, Message> = match &app.proj.walk.anchor_note {
        Some(note) => container(
            text(note.clone())
                .size(ts::SMALL)
                .color(theme::warning())
                .wrapping(iced::widget::text::Wrapping::Word),
        )
        .padding([0, 8])
        .width(Fill)
        .into(),
        None => slot(),
    };

    // Before it is laid out (`prepared`), its words as they are, in the
    // size and lines they come in (`render_prepared`'s), fainter.
    let body: Element<'_, Message> = if app.proj.walk.prepared.is_empty() {
        text(step.said().into_owned())
            .size(theme::PROSE_SIZE)
            .color(theme::dim())
            .width(Fill)
            .into()
    } else {
        Column::with_children(render_prepared(app, &app.proj.walk.prepared))
            .spacing(8)
            .width(Fill)
            .into()
    };
    // From its top for each step and tour (`fresh`), not where the last
    // step's narration was scrolled to.
    let narration = crate::ui::fresh::fresh_for(
        &(&wt.title, &wt.scope, cur),
        scrollable(container(body).padding(Padding {
            top: 0.0,
            right: super::chrome::BAR_GUTTER,
            bottom: 8.0,
            left: 8.0,
        }))
        .direction(thin_scroll())
        .style(theme::overlay_scrollbar)
        .height(Fill),
    );

    container(column![nav, note, ways(app, wt, cur), narration])
        .height(Length::Fixed(height))
        .into()
}

/// Where a walkthrough that forks goes on from the stop being walked: each
/// way, in words and to the stop it leads to — and, where ways join, the
/// stops it is also reached from that the reader has not walked. Nothing
/// for a tour that is a path.
fn ways<'a>(
    app: &'a App,
    wt: &'a crate::walkthrough::Walkthrough,
    cur: usize,
) -> Element<'a, Message> {
    if !crate::walkthrough::is_graph(wt) {
        return slot();
    }
    let all = crate::walkthrough::edges(wt);
    let name = |i: usize| -> String {
        let step = &wt.steps[i];
        step.symbol.clone().unwrap_or_else(|| step.title.clone())
    };
    let go = |i: usize, words: String| -> Element<'a, Message> {
        button(
            text(words)
                .size(ts::SMALL)
                .color(theme::fg())
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
        )
        .style(theme::secondary_button)
        .padding([4, 10])
        .on_press(Message::Walk(WalkMsg::Goto {
            scope: wt.scope.clone(),
            step: i,
        }))
        .into()
    };
    let mut lines = column![].spacing(6);
    let out: Vec<&crate::walkthrough::Link> = all.iter().filter(|l| l.from == cur).collect();
    if out.len() > 1 {
        let mut choices: Vec<Element<'a, Message>> = vec![
            text(tr!("Next:"))
                .size(ts::SMALL)
                .color(theme::dim())
                .into(),
        ];
        for way in out {
            let words = match &way.when {
                Some(when) => format!("{} ({when})", name(way.to)),
                None => name(way.to),
            };
            choices.push(go(way.to, words));
        }
        lines = lines.push(
            iced::widget::Row::with_children(choices)
                .spacing(6)
                .align_y(iced::Center)
                .wrap(),
        );
    }
    let walked = &app.proj.walk.trail;
    let missed: Vec<usize> = all
        .iter()
        .filter(|l| l.to == cur && !walked.contains(&l.from))
        .map(|l| l.from)
        .collect();
    let into = all.iter().filter(|l| l.to == cur).count();
    if into > 1 && !missed.is_empty() {
        let mut also: Vec<Element<'a, Message>> = vec![
            text(tr!("Also reached from:"))
                .size(ts::SMALL)
                .color(theme::dim())
                .into(),
        ];
        for from in missed {
            also.push(go(from, name(from)));
        }
        lines = lines.push(
            iced::widget::Row::with_children(also)
                .spacing(6)
                .align_y(iced::Center)
                .wrap(),
        );
    }
    container(lines)
        .padding(Padding {
            top: 0.0,
            right: 8.0,
            bottom: 8.0,
            left: 8.0,
        })
        .width(Fill)
        .into()
}

pub(crate) fn files_tab(app: &App) -> Element<'_, Message> {
    let Some(project) = &app.proj.project else {
        // Same centered empty-state pattern as the other tabs (Trail, Marks, …).
        // No action button here: the open/connect actions live in the centered
        // welcome hero, so the sidebar just states what's going on.
        return if app.scanning {
            empty_state(Glyph::Search, tr!("Scanning…"), "", None)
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
    if project.tree.dirs.is_empty() && project.tree.files.is_empty() {
        return compact_empty_state(Glyph::Folder, tr!("Nothing Here To Read"));
    }
    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    let filter = app.file_filter.trim();
    // The row the keyboard rests on, drawn so while the tree has it.
    let cursor = app.tree_cursor_rel();
    let cursor = cursor.as_deref();
    if filter.is_empty() {
        append_tree_rows(&mut rows, &project.tree, "", 0, app, cursor);
    } else {
        filtered_file_rows(&mut rows, project, filter, app, cursor);
        if rows.is_empty() {
            return empty_state(Glyph::Filter, tr!("No Matching Files"), "", None);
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
            right: 10.0,
            bottom: 12.0,
            left: 10.0,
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
    // A right-click on a row opens its menu where the click was: the row
    // says which (`mouse_area`), this says where, in the window.
    let tree = super::RightPress::new(tree, |at| {
        Message::Project(ProjectMsg::TreeMenuAt { x: at.x, y: at.y })
    });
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
    // Named for the ring, as the view it is: the status bar was blank on it.
    super::jump::field_named(
        super::tree_keys::TreeKeys::new(tree, super::files_tree_keys_id())
            .release(app.code_focused || held_above)
            .cursor_row_y(cursor_row_y),
        tr!("Files"),
    )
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
/// folders' rows (as [`append_tree_rows`] lays them out), or, filtered, the
/// files the filter lists.
pub(crate) fn tree_rows(app: &App) -> Vec<TreeRow> {
    let Some(project) = &app.proj.project else {
        return Vec::new();
    };
    let filter = app.file_filter.trim();
    if !filter.is_empty() {
        return filtered_files(project, filter)
            .map(|f| TreeRow {
                rel: f.rel.clone(),
                dir: false,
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
    walk(&project.tree, "", &app.proj.expanded, &mut rows);
    rows
}

/// Whether the Files view shows any row for the keyboard to rest on: a
/// file the filter lists, or, unfiltered, anything in the project.
pub(crate) fn tree_has_rows(app: &App) -> bool {
    let Some(project) = &app.proj.project else {
        return false;
    };
    let filter = app.file_filter.trim();
    if filter.is_empty() {
        !project.tree.dirs.is_empty() || !project.tree.files.is_empty()
    } else {
        filtered_files(project, filter).next().is_some()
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

/// Most files the filter lists: a filter as short as one letter matches
/// most of a large project, and the list is for picking, not browsing.
const FILTER_LIMIT: usize = 400;

/// The files the Files view's filter lists, in its order: every file whose
/// path holds the filter (any case, its ends trimmed), at most
/// [`FILTER_LIMIT`]. Enter in the filter opens the first.
pub(crate) fn filtered_files<'a>(
    project: &'a crate::Project,
    filter: &str,
) -> impl Iterator<Item = &'a crate::fs_scan::FileEntry> {
    let needle = filter.trim().to_lowercase();
    project
        .files
        .iter()
        .filter(move |f| !needle.is_empty() && f.rel.to_lowercase().contains(&needle))
        .take(FILTER_LIMIT)
}

/// Whether the file tree's menu is open on the row for `rel`: that row is
/// ringed while it is, as the keys' row is — lit, the open file's row read
/// as the one the menu was for.
fn menu_on(app: &App, rel: &str) -> bool {
    app.proj.tree_menu.as_ref().is_some_and(|m| m.rel == rel)
}

/// The Files view narrowed by its filter: every file whose path holds it
/// (any case), as its name with its folder beside it.
fn filtered_file_rows<'a>(
    rows: &mut Vec<Element<'a, Message>>,
    project: &'a crate::Project,
    filter: &str,
    app: &'a App,
    cursor: Option<&str>,
) {
    for f in filtered_files(project, filter) {
        let (folder, name) = f.rel.rsplit_once('/').unwrap_or(("", f.rel.as_str()));
        let is_current = app.active_viewer().is_some_and(|v| v.rel == f.rel);
        let menu = Message::Project(ProjectMsg::TreeMenuFor {
            rel: f.rel.clone(),
            dir: false,
        });
        rows.push(
            mouse_area(
                button(
                    row![
                        super::file_icon::file_icon(name, 14.0, theme::dim()),
                        text(crate::highlight::in_order(name))
                            .size(ts::BASE)
                            .color(if is_current {
                                theme::fg_bright()
                            } else {
                                theme::fg()
                            })
                            .wrapping(Wrapping::None),
                        text(crate::highlight::in_order(folder))
                            .size(ts::SMALL)
                            .color(theme::dim())
                            .wrapping(Wrapping::None),
                        space().width(Fill),
                        file_change_mark(app, &f.rel),
                    ]
                    .spacing(6)
                    .align_y(iced::Center),
                )
                .style(theme::tree_row(
                    is_current,
                    cursor == Some(f.rel.as_str()) || menu_on(app, &f.rel),
                ))
                .width(Fill)
                .height(Length::Fixed(TREE_ROW_H))
                .padding([0, 8])
                .on_press(super::heard::row(
                    || f.rel.clone(),
                    Message::Editor(EditorMsg::OpenRel {
                        rel: f.rel.clone(),
                        line: None,
                    }),
                )),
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
        right: 8.0,
        bottom: 0.0,
        left: indent,
    };

    for (name, child) in &node.dirs {
        let rel = join_rel(prefix, name);
        let expanded = app.proj.expanded.contains(&rel);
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
            quiet_icon(Glyph::Folder, theme::fg_muted()),
            // A name in the order it is spelled (`highlight::in_order`).
            ts::set_in(
                text(crate::highlight::in_order(name))
                    .color(theme::fg_muted())
                    .wrapping(Wrapping::None),
                TREE_ROW_H,
                ts::INTER,
                ts::BASE,
            ),
            space().width(Fill),
            dir_change_mark(app, &rel, child),
        ]
        .spacing(6)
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
        // A file git tracks although the ignore rules would hide it: listed
        // (what the repository contains is never invisible), and said so.
        let mark: Element<'_, Message> = if app.proj.tracked_ignored.contains(&rel) {
            text(crate::i18n::lookup(TRACKED_IGNORED_MARK))
                .size(ts::CAPTION)
                .color(theme::dim())
                .wrapping(Wrapping::None)
                .into()
        } else {
            space().width(0).into()
        };
        let content = row![
            space().width(12), // align names under the folders' chevron column
            super::file_icon::file_icon(
                name,
                14.0,
                if is_current {
                    theme::fg()
                } else {
                    theme::dim()
                }
            ),
            ts::set_in(
                text(crate::highlight::in_order(name))
                    .font(if is_current {
                        crate::fonts::UI_MEDIUM
                    } else {
                        crate::fonts::UI
                    })
                    .color(if is_current {
                        theme::fg()
                    } else {
                        theme::fg_muted()
                    })
                    .wrapping(Wrapping::None),
                TREE_ROW_H,
                ts::INTER,
                ts::BASE,
            ),
            mark,
            space().width(Fill),
            file_change_mark(app, &rel),
        ]
        .spacing(6)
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

    let input = text_input(tr!("Search text"), &app.proj.search.query)
        .id(search_input_id())
        .on_input(|v| Message::Nav(NavMsg::SearchQueryChanged(v)))
        .on_submit(Message::Nav(NavMsg::SearchSubmitted));
    let input = side_field(input, &app.proj.search.query, tr!("Search text"));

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
            tr!("Match case"),
            app.proj.search.case_sensitive,
            SearchOpt::Case
        ),
        chip(
            "W",
            tr!("Whole word"),
            app.proj.search.whole_word,
            SearchOpt::WholeWord
        ),
        chip(
            ".*",
            tr!("Regular expression"),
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
    let include = side_field(
        include,
        &app.proj.search.include,
        tr!("Files to include (e.g. src/**)"),
    );
    let exclude = text_input(tr!("Files to exclude"), &app.proj.search.exclude)
        .on_input(|v| Message::Nav(NavMsg::SearchExcludeChanged(v)))
        .on_submit(Message::Nav(NavMsg::SearchSubmitted));
    let exclude = side_field(exclude, &app.proj.search.exclude, tr!("Files to exclude"));

    let status_line = if let Some(err) = &app.proj.search.error {
        // As clew-core, or the host, said it: in the reader's language.
        Some((crate::i18n::message(err), theme::danger()))
    } else if app.proj.search.running {
        Some((tr!("Searching…").to_string(), theme::dim()))
    } else if app.proj.search.ran {
        let n = app.proj.search.hits.len();
        let msg = if n >= crate::search::MAX_HITS {
            tr!("{n}+ matches (capped)", n = n)
        } else {
            crate::app::count_matches(n)
        };
        Some((msg, theme::dim()))
    } else if app.proj.search.query.trim().chars().count() == 1 {
        // One character, which matches most of a project, is searched for
        // only when asked (see `search_when_typing_pauses`).
        Some((tr!("Keep typing to search").to_string(), theme::dim()))
    } else {
        None
    };

    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    let mut last_rel: Option<&str> = None;
    // What a preview has beside its line number, inside the view's and the
    // row's padding and clear of the scrollbar: a longer line is cut there
    // with an ellipsis, not clipped mid-letter at the panel's edge.
    let preview_room =
        (app.sidebar_width - 2.0 * 8.0 - (8.0 + 6.0) - (36.0 + 4.0) - crate::ui::SCROLLBAR_W - 2.0)
            .max(0.0);
    for (i, hit) in app.proj.search.hits.iter().enumerate() {
        if last_rel != Some(hit.rel.as_str()) {
            last_rel = Some(hit.rel.as_str());
            rows.push(group_header(&hit.rel));
        }
        rows.push(
            button(
                row![
                    text(hit.line.to_string())
                        .size(ts::SMALL)
                        .color(theme::dim())
                        .width(36),
                    search_preview(app, i, &hit.preview, preview_room),
                ]
                .spacing(4),
            )
            .style(theme::list_row(false))
            .width(Fill)
            .padding(Padding {
                top: 1.0,
                right: 6.0,
                bottom: 1.0,
                left: 8.0,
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

    // A language server's list (the references to a name, its several
    // definitions) is a list of its own, headed by what it lists, with a way
    // back to the search: it took the search's place under the search's
    // own empty fields, "(references)" the only word of what it was.
    let mut col = match &app.proj.search.listing {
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
    .padding(Padding {
        top: 0.0,
        right: SIDE_PAD,
        bottom: 8.0,
        left: SIDE_PAD,
    });
    if let Some((status, color)) = status_line {
        col = col.push(text(status).size(ts::SMALL).color(color));
    }
    col.push(
        scrollable(Column::with_children(rows).width(Fill))
            .direction(thin_scroll())
            .style(theme::overlay_scrollbar)
            .height(Fill),
    )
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
    let mark = theme::with_alpha(theme::find(), 0.35);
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
            .filter(|s| s.name == name && matches!(s.kind.as_str(), "function" | "method"))
            .map(|s| s.line)
            .collect();
        (!starts.is_empty()).then_some(starts)
    });
    match (label, starts) {
        // Inside the function, not at its head: its line too, as a stop
        // noted by line says it — two stops in give_back() read as the same
        // place twice.
        (Some(name), Some(starts)) => match loc.line {
            Some(line) if !starts.contains(&line) => format!("{name}():{line}"),
            _ => format!("{name}()"),
        },
        // A stop recorded by its line: the function it was in, and the
        // line — "pricing.py:20" did not say it was inside discounts().
        (None, _) => match loc
            .line
            .and_then(|line| Some((app.function_around(&loc.path, line)?, line)))
        {
            Some((name, line)) => format!("{name}():{line}"),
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

/// The TRAIL tab: the navigation history as a tree. Backtracking then exploring
/// elsewhere branches (the old path is kept), so this is the full reading trail.
/// Indentation follows the tree depth; nodes with children can be collapsed;
/// click a node to jump. Rows are the panel's width, as the file tree's are;
/// a name too long for it is cut at the edge.
pub(crate) fn trail_tab(app: &App) -> Element<'_, Message> {
    // Files found no longer there are left out of it, as the sheet's trail
    // row leaves them: listed here, a press on one said only the system's
    // error.
    let visits: Vec<_> = app
        .proj
        .history
        .flatten_with(&app.proj.trail_collapsed)
        .into_iter()
        .filter(|v| !app.proj.gone_files.contains(&v.loc.path))
        .collect();
    if visits.is_empty() {
        return empty_state(Glyph::Minimap, tr!("No Reading Trail Yet"), "", None);
    }

    // Its name at the line for words, as every list's heading is; its
    // Clear's word ending where the rows' bands do less their padding.
    let header = section_head(
        tr!("Reading trail"),
        Some(head_action(
            tr!("Clear"),
            tr!("Clear the trail"),
            Message::Reading(ReadingMsg::HistoryClear),
        )),
        SIDE_PAD,
    );

    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    for v in &visits {
        // Indented under each fork above it — a hop that just followed the
        // one before stays in line — and capped: past ~8 branches a deep one
        // would push the node off the panel's right edge. The steps are the
        // forks' lines: where each branch begins, and which branch a row is
        // on. Without them a fork's branches sat one under another at one
        // indent and read as a single path.
        let shown = v.indent.min(TRAIL_MAX_STEPS);
        let lead_w = (shown + 1) as f32 * TRAIL_STEP;
        // What is left for its name and file after the row's lines, mark
        // and icon: cut with an ellipsis, where they were cut bare.
        // A folded fork's count of what it hides, at the row's end: its
        // fold said only that something was under it, not how much.
        let hides = (v.collapsed && v.hidden > 0).then(|| format!("+{}", v.hidden));
        let hides_w = hides.as_deref().map_or(0.0, |n| {
            super::steady::width_of(n, ts::CAPTION, crate::fonts::UI) + 6.0
        });
        let room = (app.sidebar_width
            - 2.0 * SIDE_PAD
            - lead_w
            - 12.0
            - 2.0 * 6.0
            - (SIDE_TEXT_X - SIDE_PAD)
            - 8.0
            - hides_w
            - crate::ui::SCROLLBAR_W)
            .max(0.0);

        // Its mark: where the trail forks, the fork's fold — its line
        // running on down to its branches while they are shown — and
        // elsewhere a dot. Either is the accent for where the reader is,
        // and the tree's grey elsewhere. The dots are drawn shapes rather
        // than a tiny "●" glyph (text stays at or above the type scale's
        // floor). The fold was a column of its own left of the marks, with
        // a ⋔ beside it: the marks of a forked trail stood 18 further in
        // than a straight one's.
        let mark_color = if v.is_current {
            theme::accent()
        } else {
            theme::dim()
        };
        let mark: Element<'_, Message> = if v.has_children && (v.forks || v.collapsed) {
            let does = if v.collapsed {
                tr!("Show its branches")
            } else {
                tr!("Hide its branches")
            };
            let fold = button(
                container(glyph::icon(
                    if v.collapsed {
                        Glyph::ChevronRight
                    } else {
                        Glyph::ChevronDown
                    },
                    mark_color,
                    10.0,
                ))
                .center(Fill),
            )
            .style(theme::list_row(false))
            .width(Length::Fixed(TRAIL_STEP))
            .height(Length::Fixed(TRAIL_STEP))
            .padding(0)
            .on_press(super::heard::said_to_with(
                does,
                || stop_label(app, &v.loc, v.label.as_deref()),
                Message::Reading(ReadingMsg::TrailToggleCollapse {
                    id: v.id,
                    loc: v.loc.clone(),
                }),
            ));
            let fold = super::toolbar::tip_at(fold, does, None, tooltip::Position::Bottom);
            let below: Element<'_, Message> = if v.collapsed {
                space().height(Fill).into()
            } else {
                iced::widget::canvas(TrailStub)
                    .width(Length::Fixed(TRAIL_STEP))
                    .height(Fill)
                    .into()
            };
            column![space().height(Fill), fold, below]
                .width(Length::Fixed(TRAIL_STEP))
                .height(Fill)
                .into()
        } else {
            container(trail_dot(mark_color))
                .center_x(Length::Fixed(TRAIL_STEP))
                .center_y(Fill)
                .into()
        };
        // The lines and the mark, side by side with no gap: a fork's line
        // runs under its mark, and a branch's ├ reaches its first mark.
        let lead = Row::new()
            .extend((shown > 0).then(|| {
                iced::widget::canvas(TrailGuides(v.guides[..shown].to_vec()))
                    .width(Length::Fixed(shown as f32 * TRAIL_STEP))
                    .height(Fill)
                    .into()
            }))
            .push(mark)
            .width(Length::Fixed(lead_w))
            .height(Fill);
        // The row's band is as wide as the file tree's — its depth indents
        // what is in it, not the band — and the place being read is the
        // row lit as the open file is, its name in the medium weight.
        let name_font = if v.is_current {
            crate::fonts::UI_MEDIUM
        } else {
            crate::fonts::UI
        };
        let jump = button(
            Row::new()
                .push(lead)
                .push(container(glyph::icon(Glyph::File, theme::dim(), 12.0)).width(12))
                .push(
                    container(column![
                        text(super::steady::elide_end(
                            &stop_label(app, &v.loc, v.label.as_deref()),
                            ts::BODY,
                            name_font,
                            room,
                        ))
                        .size(ts::BODY)
                        .font(name_font)
                        .color(theme::fg())
                        .wrapping(Wrapping::None),
                        text(super::steady::elide_start(
                            &trail_caption(app, v),
                            ts::CAPTION,
                            crate::fonts::UI,
                            room,
                        ))
                        .size(ts::CAPTION)
                        .color(theme::dim())
                        .wrapping(Wrapping::None),
                    ])
                    .padding([3, 0])
                    .width(Fill)
                    .clip(true),
                )
                .extend(hides.map(|n| {
                    text(n)
                        .size(ts::CAPTION)
                        .color(theme::dim())
                        .wrapping(Wrapping::None)
                        .into()
                }))
                .spacing(6)
                .align_y(iced::Center),
        )
        .style(theme::list_row(v.is_current))
        .width(Fill)
        // Its first mark at the line for words, under the trail's name;
        // no room above or below, so the forks' lines run on unbroken from
        // row to row (the words keep theirs).
        .padding(Padding {
            top: 0.0,
            right: 8.0,
            bottom: 0.0,
            left: SIDE_TEXT_X - SIDE_PAD,
        })
        .on_press(super::heard::row(
            || stop_label(app, &v.loc, v.label.as_deref()),
            Message::Reading(ReadingMsg::HistoryJump {
                id: v.id,
                loc: v.loc.clone(),
            }),
        ));

        rows.push(jump.into());
    }
    column![
        header,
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

/// A step of the trail's indent: one fork's column, its line down the
/// middle; a row's mark is one step wide too, so a fork's line runs on
/// under its fold.
const TRAIL_STEP: f32 = 14.0;
/// The most steps the trail indents: past ~8 branches a deep one would push
/// the row off the panel's right edge.
const TRAIL_MAX_STEPS: usize = 8;

/// The colour of the forks' lines: quieter than the marks they join.
fn trail_line_color() -> iced::Color {
    iced::Color {
        a: 0.45,
        ..theme::dim()
    }
}

/// The forks' lines across a trail row ([`crate::history::Guide`]), one
/// [`TRAIL_STEP`] for each fork above it.
struct TrailGuides(Vec<crate::history::Guide>);

impl iced::widget::canvas::Program<Message> for TrailGuides {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: iced::Rectangle,
        _cursor: iced::advanced::mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        use crate::history::Guide;
        use iced::widget::canvas::{Frame, Path, Stroke};
        let mut frame = Frame::new(renderer, bounds.size());
        let pen = Stroke::default()
            .with_width(1.0)
            .with_color(trail_line_color());
        let (h, mid) = (bounds.height, (bounds.height / 2.0).round());
        let p = iced::Point::new;
        for (step, guide) in self.0.iter().enumerate() {
            // On the pixel grid, so a 1 px line is one pixel, not two half.
            let x = (step as f32 * TRAIL_STEP + TRAIL_STEP / 2.0).floor() + 0.5;
            match guide {
                Guide::Clear => {}
                Guide::Through => frame.stroke(&Path::line(p(x, 0.0), p(x, h)), pen),
                // A branch begins: across to its mark, the line going on
                // (├) or, for the fork's last branch, turning (└).
                Guide::Tee | Guide::Elbow => {
                    let end = if *guide == Guide::Tee { h } else { mid };
                    frame.stroke(&Path::line(p(x, 0.0), p(x, end)), pen);
                    frame.stroke(
                        &Path::line(p(x, mid + 0.5), p(bounds.width, mid + 0.5)),
                        pen,
                    );
                }
            }
        }
        vec![frame.into_geometry()]
    }
}

/// Under a fork's fold, its line on down to its first branch.
struct TrailStub;

impl iced::widget::canvas::Program<Message> for TrailStub {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: iced::Rectangle,
        _cursor: iced::advanced::mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        use iced::widget::canvas::{Frame, Path, Stroke};
        let mut frame = Frame::new(renderer, bounds.size());
        let x = (TRAIL_STEP / 2.0).floor() + 0.5;
        frame.stroke(
            &Path::line(iced::Point::new(x, 2.0), iced::Point::new(x, bounds.height)),
            Stroke::default()
                .with_width(1.0)
                .with_color(trail_line_color()),
        );
        vec![frame.into_geometry()]
    }
}

/// What a trail row says under its name: the file a place is in — or, for
/// a whole file, the folder it is in: "pricing.py" over
/// "teashop/pricing.py" said its name twice.
fn trail_caption(app: &App, v: &crate::history::Visit) -> String {
    let rel = rel_of(app, &v.loc.path);
    // A named place says its file; one its name already gives ("pricing.py",
    // "pricing.py:42") says the folder the file is in — the project's own,
    // by its name, for one at its root. Named by the function its line is
    // in ("main():12", `stop_label`) is named too: it said "teashop/" under
    // that, and "main.py" under "main()".
    let named = v.label.is_some()
        || v.loc
            .line
            .is_some_and(|line| app.function_around(&v.loc.path, line).is_some());
    if named {
        return rel;
    }
    match rel.rsplit_once('/') {
        Some((dir, _)) => format!("{dir}/"),
        None => app
            .proj
            .project
            .as_ref()
            .and_then(|p| p.root.file_name())
            .map(|n| format!("{}/", n.to_string_lossy()))
            .unwrap_or_default(),
    }
}

pub(crate) fn marks_tab(app: &App) -> Element<'_, Message> {
    if app.proj.bookmarks.is_empty() {
        return empty_state(Glyph::Bookmark, tr!("No Bookmarks Yet"), "", None);
    }

    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    let mut last_rel: Option<&str> = None;
    // What a preview has beside its line number and the row's pencil and ✕,
    // inside the list's inset: cut to it with an ellipsis — cut at 48
    // characters, a narrower panel clipped it mid-letter.
    let preview_room = (app.sidebar_width
        - 2.0 * SIDE_PAD
        - 8.0
        - 4.0
        - 36.0
        - 4.0
        - 2.0 * 2.0
        - 2.0 * REMOVE_SIDE
        - crate::ui::SCROLLBAR_W
        - 4.0)
        .max(0.0);
    for bm in &app.proj.bookmarks {
        if last_rel != Some(bm.rel.as_str()) {
            last_rel = Some(bm.rel.as_str());
            rows.push(group_header(&bm.rel));
        }
        // Clip the preview to its own column so a long line never draws over the
        // trailing pencil/✕ icons; truncate with an ellipsis for the cut affordance.
        // A blank line says so: its row showed its number and nothing else.
        let line_text = crate::highlight::line_in_order(&bm.preview);
        let preview = if line_text.trim().is_empty() {
            text(tr!("(blank line)"))
                .size(ts::BODY)
                .color(theme::dim())
                .wrapping(Wrapping::None)
        } else {
            text(super::steady::cut(
                &line_text,
                preview_room,
                ts::BODY,
                crate::fonts::UI,
            ))
            .size(ts::BODY)
            .wrapping(Wrapping::None)
        };
        let top = row![
            text(bm.line.to_string())
                .size(ts::SMALL)
                .color(theme::dim())
                .width(36),
            container(preview).clip(true).width(Fill),
        ]
        .spacing(4)
        .width(Fill);
        // A saved note shows as a wrapped dim line under the preview.
        let main: Element<'_, Message> = match &bm.note {
            Some(note) => column![
                top,
                container(
                    text(note)
                        .size(ts::CAPTION)
                        .color(theme::fg_muted())
                        .wrapping(Wrapping::Word)
                )
                .padding(Padding {
                    top: 0.0,
                    right: 4.0,
                    bottom: 0.0,
                    left: 40.0
                }),
            ]
            .spacing(1)
            .width(Fill)
            .into(),
            None => top.into(),
        };
        // The whole row is one full-width button (jump); the pencil/✕ are inner
        // buttons that capture their own clicks, so the highlight spans the row.
        // Each icon says what it does where the pointer rests: a pencil and
        // a × said nothing, and × might only have hidden the row. Each is
        // said by the line it is done to ("Remove: …"). The pencil keeps
        // its colour: in the accent, it says the line has a note.
        let pencil = super::chrome::row_toggle(
            Glyph::Edit,
            if bm.note.is_some() {
                theme::accent()
            } else {
                theme::dim()
            },
            if bm.note.is_some() {
                tr!("Edit note")
            } else {
                tr!("Add a note")
            },
            super::heard::said_to_with(
                tr!("Edit note"),
                || format!("{} {}", bm.rel, bm.line),
                Message::Reading(ReadingMsg::BookmarkNoteEdit(bm.rel.clone(), bm.line)),
            ),
        );
        let close = super::chrome::remove_button(
            tr!("Remove bookmark"),
            super::heard::said_to_with(
                tr!("Remove"),
                || format!("{} {}", bm.rel, bm.line),
                Message::Reading(ReadingMsg::BookmarkRemoved {
                    rel: bm.rel.clone(),
                    line: bm.line,
                }),
            ),
        );
        rows.push(
            button(row![main, pencil, close].spacing(2).align_y(iced::Center))
                .style(theme::list_row(false))
                .width(Fill)
                .padding(Padding {
                    top: 2.0,
                    right: 4.0,
                    bottom: 2.0,
                    left: 8.0,
                })
                .on_press(super::heard::row(
                    || format!("{} {}", bm.rel, bm.line),
                    Message::Editor(EditorMsg::OpenRel {
                        rel: bm.rel.clone(),
                        line: Some(bm.line),
                    }),
                ))
                .into(),
        );
    }

    // Titled as the other lists are ("Reading trail", "History"): it was
    // the one view whose rows began with no name over them. Its count
    // ends where the rows' × do, as the notes' count ends at their pencils.
    let header = section_head(
        tr!("Bookmarks"),
        Some(
            text(super::statusbar::thousands(app.proj.bookmarks.len()))
                .size(ts::SMALL)
                .color(theme::fg_muted())
                .wrapping(Wrapping::None)
                .into(),
        ),
        SIDE_TEXT_X + 4.0,
    );
    column![
        header,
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

/// The NOTES tab: every reading note grouped by file, with progress. Each note
/// jumps to its symbol's live line; a note whose symbol has vanished is flagged
/// "detached" (it opens the file top) rather than pointing at the wrong code.
/// The Reading notes view: the outline of the open file — where a symbol
/// is marked understood or given a note — over every note in the project.
pub(crate) fn notes_tab(app: &App) -> Element<'_, Message> {
    if app.active_viewer().is_none() {
        return column![
            section_head(tr!("All notes"), notes_export(app), SIDE_PAD - 2.0),
            notes_list(app)
        ]
        .into();
    }
    // Laid out where the room is known (`responsive`), which a gathering of
    // what voice can press never does: built once more for it, here.
    if super::heard::gathering() {
        drop(outline_content(app));
        drop(notes_export(app));
        drop(notes_list(app));
    }
    // The file's outline takes what its rows need, up to half the room,
    // cut where a row ends; All notes the rest. Halved between them, the
    // outline's list ended in a sliver of a row it had no room for, on the
    // rule over All notes. An outline with nothing in it says so in half.
    let heights = outline_row_heights(app);
    let lists = iced::widget::responsive(move |room| {
        let outline = if heights.is_empty() {
            Length::FillPortion(1)
        } else {
            Length::Fixed(outline_share(&heights, room.height))
        };
        column![
            container(outline_content(app)).height(outline),
            hairline(),
            section_head(tr!("All notes"), notes_export(app), SIDE_PAD - 2.0),
            container(notes_list(app)).height(Length::FillPortion(1)),
        ]
        .height(Fill)
        .into()
    });
    // The count's words end where the rows' pencils do; the Export button's,
    // inside its own padding, the same.
    column![
        section_head(
            tr!("In this file"),
            super::panes::outline_understood(app),
            SIDE_TEXT_X + 4.0
        ),
        lists,
    ]
    .into()
}

/// The height of each row of the open file's outline, as
/// `panes::outline_content` lays them out: a tree row's line, and under a
/// symbol's a caption's line, a pixel apart, for its summary (inline
/// summaries shown, a function explained) and one for the reader's note,
/// with 2 under them. Empty with no outline.
fn outline_row_heights(app: &App) -> Vec<f32> {
    let Some(v) = app.active_viewer() else {
        return Vec::new();
    };
    let under_line = 1.0
        + iced::widget::text::LineHeight::default()
            .to_absolute(ts::CAPTION.into())
            .0;
    // As the outline finds them: the first note on a name is its note.
    let mut notes: std::collections::HashMap<&str, &crate::notes::Note> =
        std::collections::HashMap::new();
    for n in app.proj.notes.iter().filter(|n| n.rel == v.rel) {
        notes.entry(n.symbol.as_str()).or_insert(n);
    }
    let ordinals = crate::outline::fn_ordinals(&v.symbols);
    let keys = crate::notes::note_keys(&v.symbols);
    let groups = app.outline_groups(v);
    crate::app::outline_entries(&v.symbols, &groups)
        .into_iter()
        .map(|entry| {
            let crate::app::OutlineEntry::Symbol { index, .. } = entry else {
                return TREE_ROW_H;
            };
            let symbol = &v.symbols[index];
            let summary = app.show_inline_summaries
                && matches!(symbol.kind.as_str(), "function" | "method")
                && app
                    .proj
                    .explain
                    .cache
                    .get(&crate::explain::Node::Function {
                        file: v.abs.clone(),
                        name: symbol.name.clone(),
                        ordinal: ordinals[index],
                    })
                    .is_some_and(|c| !crate::explain::is_error_summary(&c.summary));
            let note = notes
                .get(keys[index].as_str())
                .is_some_and(|n| !n.text.is_empty());
            match usize::from(summary) + usize::from(note) {
                0 => TREE_ROW_H,
                under => TREE_ROW_H + under as f32 * under_line + 2.0,
            }
        })
        .collect()
}

/// How tall the open file's outline stands over All notes in `room`: as
/// its rows, `heights`, need, up to half the room — ended where a row ends,
/// so no part of one shows — and at least its first row.
fn outline_share(heights: &[f32], room: f32) -> f32 {
    let most = room / 2.0;
    let mut taken = 0.0;
    for &row in heights {
        if taken + row > most {
            break;
        }
        taken += row;
    }
    if taken > 0.0 {
        taken
    } else {
        heights.first().copied().unwrap_or(0.0)
    }
}

/// How far a sidebar view's boxes — fields, switches, rows' bands — stand
/// in from its edges: the views' switch above them, and the Files view's
/// filter and rows, do.
pub(crate) const SIDE_PAD: f32 = 10.0;
/// Where a sidebar view's words and marks begin: its title's icon, its
/// sections' names, and the first mark of a row in a band.
pub(crate) const SIDE_TEXT_X: f32 = 14.0;

/// A section's name, at the sidebar's line for words, and what it counts
/// or offers at its other end, `right` in from the edge. The Your notes
/// view's count stood on a line of its own under its name, 4 to the left
/// of it, and the rows' circles 6 further left again. Its name in the one
/// style the side columns' headings have (`explain_view::section_label`):
/// in a semibold sentence of its own, the sidebar's headings read as
/// another kind of thing than the margin's beside them.
fn section_head<'a>(
    name: &'a str,
    end: Option<Element<'a, Message>>,
    right: f32,
) -> Element<'a, Message> {
    container(
        row![
            super::explain_view::section_label(name),
            space().width(Fill),
        ]
        .extend(end)
        .spacing(8)
        .align_y(iced::Center),
    )
    .padding(Padding {
        top: 8.0,
        right,
        bottom: 4.0,
        left: SIDE_TEXT_X,
    })
    .into()
}

/// The notes exported, as one Markdown file — here, where they are: none
/// yet, nothing to export.
fn notes_export(app: &App) -> Option<Element<'_, Message>> {
    if app.proj.notes.is_empty() {
        return None;
    }
    Some(head_action(
        tr!("Export…"),
        tr!("Export notes"),
        Message::Export(ExportMsg::Start),
    ))
}

/// Words to press at the end of a list's heading ([`section_head`]) — the
/// notes' Export…, the trail's Clear: quiet, in the size of the counts
/// other headings end with, lit under the pointer, offered to voice as
/// `said`. The trail's Clear was a caption-sized word in a row's band.
fn head_action<'a>(label: &'a str, said: &'a str, msg: Message) -> Element<'a, Message> {
    button(text(label).size(ts::SMALL).color(theme::fg_muted()))
        .style(theme::toolbar_button)
        .padding([2, 8])
        .on_press(super::heard::said(said, msg))
        .into()
}

/// Every reading note in the project, file by file — the notes on
/// symbols, then those on bookmarks: a note written on a bookmark was in
/// Bookmarks alone, and this view, which says it holds the reader's notes,
/// said there were none.
fn notes_list(app: &App) -> Element<'_, Message> {
    let marked: Vec<&crate::bookmarks::Bookmark> = app
        .proj
        .bookmarks
        .iter()
        .filter(|b| b.note.as_deref().is_some_and(|n| !n.trim().is_empty()))
        .collect();
    if app.proj.notes.is_empty() && marked.is_empty() {
        return empty_state(Glyph::Note, tr!("No Notes Of Your Own Yet"), "", None);
    }

    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    let mut last_rel: Option<&str> = None;
    for n in &app.proj.notes {
        if last_rel != Some(n.rel.as_str()) {
            last_rel = Some(n.rel.as_str());
            rows.push(group_header(&n.rel));
        }
        let line = app.note_symbol_line(&n.rel, &n.symbol);
        // Leading understood toggle.
        let (cg, gcolor) = if n.understood {
            (Glyph::CheckCircle, theme::accent())
        } else {
            (Glyph::Circle, theme::dim())
        };

        // Symbol name + its live location (or a "detached" flag when orphaned).
        let loc: Element<'_, Message> = match line {
            Some(l) => text(format!("L{l}"))
                .size(ts::CAPTION)
                .color(theme::dim())
                .into(),
            None => text(tr!("symbol not found"))
                .size(ts::CAPTION)
                .color(theme::warning())
                .into(),
        };
        let head = row![
            text(&n.symbol)
                .size(ts::BODY)
                .color(if n.understood {
                    theme::dim()
                } else {
                    theme::fg()
                })
                .wrapping(Wrapping::None),
            loc,
        ]
        .spacing(6)
        .width(Fill)
        .align_y(iced::Center);
        let main: Element<'_, Message> = if n.text.is_empty() {
            head.into()
        } else {
            column![
                head,
                container(
                    text(&n.text)
                        .size(ts::CAPTION)
                        .color(theme::fg_muted())
                        .wrapping(Wrapping::Word)
                )
                .padding(Padding {
                    top: 0.0,
                    right: 4.0,
                    bottom: 0.0,
                    left: 0.0
                }),
            ]
            .spacing(1)
            .width(Fill)
            .into()
        };

        // Each icon says what it does where the pointer rests: an empty
        // circle beside "0/6 understood" was not seen to be a toggle, and
        // the pencil and × said nothing. Each is said by the symbol it is
        // done to ("Remove: …"). The circle and the pencil keep their
        // colours: in the accent, the symbol is understood, and has a note.
        let toggle = super::chrome::row_toggle(
            cg,
            gcolor,
            if n.understood {
                tr!("Mark not understood")
            } else {
                tr!("Mark understood")
            },
            super::heard::said_to(
                tr!("Understood"),
                &n.symbol,
                Message::Reading(ReadingMsg::NoteToggleUnderstood {
                    rel: n.rel.clone(),
                    symbol: n.symbol.clone(),
                }),
            ),
        );
        let pencil = super::chrome::row_toggle(
            Glyph::Edit,
            if n.text.is_empty() {
                theme::dim()
            } else {
                theme::accent()
            },
            if n.text.is_empty() {
                tr!("Add a note")
            } else {
                tr!("Edit note")
            },
            super::heard::said_to(
                tr!("Edit note"),
                &n.symbol,
                Message::Reading(ReadingMsg::NoteEditStart {
                    rel: n.rel.clone(),
                    symbol: n.symbol.clone(),
                }),
            ),
        );
        let close = super::chrome::remove_button(
            tr!("Remove note"),
            super::heard::said_to(
                tr!("Remove"),
                &n.symbol,
                Message::Reading(ReadingMsg::NoteRemove {
                    rel: n.rel.clone(),
                    symbol: n.symbol.clone(),
                }),
            ),
        );
        // The name area jumps; the toggle/pencil/✕ capture their own clicks.
        let jump = button(main)
            .style(theme::list_row(false))
            .width(Fill)
            .padding(Padding {
                top: 2.0,
                right: 4.0,
                bottom: 2.0,
                left: 4.0,
            })
            .on_press(super::heard::row(
                || n.symbol.clone(),
                Message::Reading(ReadingMsg::NoteJump {
                    rel: n.rel.clone(),
                    symbol: n.symbol.clone(),
                }),
            ));
        rows.push(
            row![toggle, jump, pencil, close]
                .spacing(1)
                .align_y(iced::Center)
                .into(),
        );
    }

    // The notes written on bookmarks: each opens its line, as its row in
    // Bookmarks does; its pencil edits it there. Under a heading of their
    // own, as the view's other lists have.
    let mut on_bookmarks: Vec<Element<'_, Message>> = Vec::new();
    if !marked.is_empty() {
        for bm in marked {
            let place = format!("{}:{}", bm.rel, bm.line);
            let note = bm.note.clone().unwrap_or_default();
            let main = column![
                row![
                    glyph::icon(Glyph::Bookmark, theme::dim(), 12.0),
                    text(place.clone())
                        .size(ts::CAPTION)
                        .color(theme::dim())
                        .wrapping(Wrapping::None),
                ]
                .spacing(6)
                .align_y(iced::Center),
                text(note)
                    .size(ts::CAPTION)
                    .color(theme::fg_muted())
                    .wrapping(Wrapping::Word),
            ]
            .spacing(1)
            .width(Fill);
            let jump = button(main)
                .style(theme::list_row(false))
                .width(Fill)
                .padding(Padding {
                    top: 2.0,
                    right: 4.0,
                    bottom: 2.0,
                    left: 8.0,
                })
                .on_press(super::heard::row(
                    || place.clone(),
                    Message::Editor(EditorMsg::OpenRel {
                        rel: bm.rel.clone(),
                        line: Some(bm.line),
                    }),
                ));
            // In the accent, as a bookmark's pencil is where it has a note.
            let pencil = super::chrome::row_toggle(
                Glyph::Edit,
                theme::accent(),
                tr!("Edit note"),
                super::heard::said_to_with(
                    tr!("Edit note"),
                    || place.clone(),
                    Message::Reading(ReadingMsg::BookmarkNoteEdit(bm.rel.clone(), bm.line)),
                ),
            );
            on_bookmarks.push(row![jump, pencil].spacing(1).align_y(iced::Center).into());
        }
    }

    // Its rows in from the view's edges as the other views' are; its
    // headings at the line for words.
    let mut list = Column::new()
        .push(
            Column::with_children(rows)
                .width(Fill)
                .padding([0.0, SIDE_PAD]),
        )
        .width(Fill);
    if !on_bookmarks.is_empty() {
        list = list
            .push(section_head(tr!("On bookmarks"), None, SIDE_PAD))
            .push(
                Column::with_children(on_bookmarks)
                    .width(Fill)
                    .padding([0.0, SIDE_PAD]),
            );
    }
    column![
        scrollable(list)
            .direction(thin_scroll())
            .style(theme::overlay_scrollbar)
            .height(Fill)
    ]
    .padding(Padding {
        top: 6.0,
        right: 0.0,
        bottom: 0.0,
        left: 0.0,
    })
    .into()
}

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

/// Short badge for an LSP SymbolKind number.
pub(crate) fn kind_short(kind: u8) -> &'static str {
    match kind {
        12 | 6 | 9 => "fn", // Function / Method / Constructor
        5 | 23 => "type",   // Class / Struct
        11 | 10 => "trait", // Interface / Enum
        2 => "mod",         // Module
        _ => "",
    }
}

/// Height of Find by meaning's build control, worded or not: the square
/// of `toolbar::busy_action`, its icon alone.
const BUILD_H: f32 = 24.0;

/// The "Ask" (semantic search) tab: a natural-language query over the embedding
/// index, with a build/refresh control and ranked results that jump to the code.
pub(crate) fn semantic_tab(app: &App) -> Element<'_, Message> {
    use crate::explain::Node;
    let n = app.proj.embed_index.entries.len();

    let input = text_input(tr!("Search by meaning"), &app.proj.semantic_query)
        .on_input(|v| Message::Semantic(SemanticMsg::QueryChanged(v)))
        .on_submit(Message::Semantic(SemanticMsg::Search));
    let input = side_field(input, &app.proj.semantic_query, tr!("Search by meaning"));

    let building = app.proj.building_embeddings;
    // It is built from the notes Explain All writes, by an embedding model:
    // with neither, there is nothing it can do, and it is drawn so — it
    // looked ready, and answered in the status bar.
    let can_build = !app.proj.explain.cache.is_empty() && app.embed_available;
    let press = (!building && can_build).then_some(Message::Semantic(SemanticMsg::BuildIndex));
    let can_press = press.is_some();
    // While it builds, the button's own icon turns, in its place: words
    // that came in for the build ("Building…", "Building the index…") moved
    // what stood beside them, and the count went for as long as it ran.
    let icon = |size: f32| -> Element<'_, Message> {
        if building {
            super::meter::spinning(crate::glyph::Glyph::Refresh, theme::accent(), size)
        } else {
            // Dimmed with its words when there is nothing it can do: its
            // icon at full strength, it looked ready.
            let tint = if can_press {
                theme::fg_muted()
            } else {
                theme::dim()
            };
            crate::glyph::icon(crate::glyph::Glyph::Refresh, tint, size)
        }
    };
    // The first build is asked for in words — nothing beside it says what
    // it is for — its icon scaled to them, as the Walkthroughs' worded
    // actions are; building again, as the other rebuilds are, by its icon.
    // Either as tall as that icon's square, so the row stands still when
    // the index comes.
    let build: Element<'_, Message> = if n == 0 {
        button(
            container(
                row![icon(13.0), text(tr!("Build index")).size(ts::SMALL)]
                    .spacing(6)
                    .align_y(iced::Center),
            )
            .height(Fill)
            .align_y(iced::Center),
        )
        .style(theme::toolbar_button)
        .height(BUILD_H)
        .padding([0, 8])
        .on_press_maybe(press.map(|m| super::heard::said(tr!("Build index"), m)))
        .into()
    } else {
        super::toolbar::busy_action(
            crate::glyph::Glyph::Refresh,
            tr!("Rebuild"),
            Some(Message::Semantic(SemanticMsg::BuildIndex)),
            building,
        )
    };
    // The index builds itself from explanation summaries (automatically, after
    // Explain All) — so the hint only reports state, never asks for a manual step.
    // (No model and no index is said below, in a sentence and a button.)
    let info: Element<'_, Message> = if n == 0 && app.proj.explain.cache.is_empty() {
        // The step that gets there, as a link — faded while it is being
        // taken: nothing is explained until the first pass ends, and the
        // link, live all through it, asked what a second one would cost.
        let running = app.proj.explain.running;
        button(super::toolbar::ai_words(
            tr!("Explain All"),
            ts::SMALL,
            if running {
                theme::dim()
            } else {
                theme::accent()
            },
        ))
        .style(theme::icon_button(false))
        .padding([2, 6])
        .on_press_maybe((!running).then(|| {
            super::heard::said(tr!("Explain All"), super::toolbar::explain_all_message(app))
        }))
        .into()
    } else {
        text(if n > 0 {
            trn!("1 indexed", "{n} indexed", n)
        } else if !app.embed_available {
            app.embed_missing.clone()
        } else {
            tr!("Preparing the index…").to_string()
        })
        .size(ts::SMALL)
        .color(theme::dim())
        .into()
    };

    // No model and no index: what it needs, and one button to set it up —
    // a greyed Build index, a small link and a line from Settings said it
    // three ways, none of them a way in.
    let unset = !app.embed_available && n == 0;
    let set_up = || {
        (
            tr!("Set Up Find by Meaning…"),
            Message::Settings(crate::SettingsMsg::OpenAt(crate::SettingsPage::Embeddings)),
        )
    };
    if unset && app.proj.semantic_results.is_empty() && !app.proj.searching_semantic {
        // With nothing to list, as every empty view says what is missing
        // (`empty_state`): a grey paragraph and a small button in its
        // corner were drawn as none of them is.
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
        return container(
            column![
                input,
                empty_state(
                    Glyph::FindMeaning,
                    tr!("No Embedding Model Yet"),
                    said,
                    Some(set_up()),
                ),
            ]
            .spacing(8)
            .padding(Padding {
                top: 0.0,
                right: SIDE_PAD,
                bottom: 8.0,
                left: SIDE_PAD,
            }),
        )
        .height(Fill)
        .into();
    }
    // Results kept from before the model went, or a search under way, are
    // listed still: under the way to set it up, where Build index (which
    // can do nothing without a model) stands.
    let head: Element<'_, Message> = if unset {
        let (label, msg) = set_up();
        button(text(label).size(ts::SMALL))
            .style(theme::secondary_button)
            .padding([4, 10])
            .on_press(super::heard::said(label, msg))
            .into()
    } else {
        row![build, space().width(Fill), info]
            .align_y(iced::Center)
            .into()
    };
    let mut rows: Vec<Element<'_, Message>> = vec![head];
    // And why the panel stays empty, said in it: a search pressed showed
    // nothing, and said why only for a moment in the status bar.
    if !app.embed_available && !app.embed_missing.is_empty() {
        rows.push(
            text(app.embed_missing.clone())
                .size(ts::SMALL)
                .color(theme::dim())
                .into(),
        );
    }
    if app.proj.searching_semantic {
        rows.push(
            text(tr!("Searching…"))
                .size(ts::SMALL)
                .color(theme::dim())
                .into(),
        );
    }
    for (node, score) in &app.proj.semantic_results {
        let label = match node {
            Node::Function { file, name, .. } | Node::Type { file, name, .. } => {
                tr!("{name} in {file}", name = name, file = rel_of(app, file))
            }
            Node::File(p) => rel_of(app, p),
            Node::Folder(p) => rel_of(app, p),
        };
        let sum = app
            .proj
            .explain
            .cache
            .get(node)
            .map(crate::app::shown_summary)
            .unwrap_or_default();
        let short: String = sum.chars().take(96).collect();
        rows.push(
            button(
                column![
                    row![
                        text(label.clone())
                            .size(ts::BODY)
                            .color(theme::accent())
                            .wrapping(Wrapping::None),
                        space().width(Fill),
                        text(tr!(
                            "{percent}%",
                            percent = crate::i18n::decimal(f64::from(*score) * 100.0, 0)
                        ))
                        .size(ts::CAPTION)
                        .color(theme::dim()),
                    ]
                    .align_y(iced::Center),
                    text(short).size(ts::CAPTION).color(theme::dim()),
                ]
                .spacing(1),
            )
            .style(theme::list_row(false))
            .width(Fill)
            .padding([3, 6])
            .on_press(super::heard::row(
                || label.clone(),
                Message::Semantic(SemanticMsg::OpenNode(node.clone())),
            ))
            .into(),
        );
    }

    container(
        // What is found scrolls to the sidebar's own edge, its bar where
        // every view's is; inside the view's room, the bar lay on the
        // end of each row.
        column![
            container(input).padding(iced::padding::right(SIDE_PAD)),
            scrollable(
                Column::with_children(rows)
                    .spacing(4)
                    .width(Fill)
                    .padding(iced::padding::right(SIDE_PAD))
            )
            .direction(thin_scroll())
            .style(theme::overlay_scrollbar)
            .height(Fill),
        ]
        .spacing(8)
        .padding(Padding {
            top: 0.0,
            right: 0.0,
            bottom: 8.0,
            left: SIDE_PAD,
        }),
    )
    .height(Fill)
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

/// A quick action of the Walkthroughs tab: its icon and words (`spoken`,
/// when a voice says it otherwise), and on the pointer what it does — each
/// has the AI write a tour, which a plain button did not say.
/// `spends`: it calls the model even while it cannot be pressed (its call
/// under way): marked so then too.
fn walk_action<'a>(
    glyph: Glyph,
    label: String,
    spoken: Option<String>,
    does: impl Into<String>,
    press: Option<Message>,
    spends: bool,
) -> Element<'a, Message> {
    // One that writes with the model is marked so, as every such control
    // is: "Where to start reading" looked like the free rows beside it.
    let spends = press.as_ref().is_some_and(crate::app::palette::spends_ai) || spends;
    // Said by its short name, and named on the ring as it shows ("Walk
    // the last run (10 stops)"): the ring said the short name alone.
    let press = press.map(|msg| {
        let msg = super::heard::said(spoken.as_deref().unwrap_or(&label), msg);
        match &spoken {
            Some(_) => super::heard::said_with(|| label.clone(), msg),
            None => msg,
        }
    });
    // At the size the view's other rows read at, its icon scaled to it: at
    // the small size they read as notes under the rows, not rows.
    let face = row![
        if spends {
            crate::glyph::icon(Glyph::Sparkle, theme::accent(), 14.0)
        } else {
            crate::glyph::icon(glyph, theme::fg_muted(), 14.0)
        },
        text(label).size(ts::BODY),
    ]
    .spacing(6)
    .align_y(iced::Center);
    let control = button(face)
        .style(theme::toolbar_button)
        .padding([4, 10])
        .width(Fill)
        .on_press_maybe(press);
    let does: String = does.into();
    let does = if spends {
        tr!("{what} (one AI call)", what = does)
    } else {
        does
    };
    super::toolbar::tip_at(control, does, None, iced::widget::tooltip::Position::Bottom)
}

/// A sidebar view's filter: the filter mark, the field, and — once there is
/// something in it — a × that empties it; Escape in it does too
/// (`escaped`). The Files view's and the API docs': the docs' was a plain
/// field of another style. At the sidebar's line for boxes, with the room
/// under it the views keep before their lists.
pub(crate) fn filter_field<'a>(
    placeholder: &'a str,
    value: &'a str,
    id: Option<iced::widget::Id>,
    on_input: fn(String) -> Message,
    on_submit: Option<Message>,
    escaped: Message,
    down: Option<Message>,
) -> Element<'a, Message> {
    container(filter_box(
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

/// A sidebar view's field, set as its filter is ([`filter_box`]): what is
/// typed at the inputs' size, in the chrome's well [`FILTER_H`] tall, its
/// edge lit while it holds something and while it has the keyboard. The
/// Walkthroughs', Search's and Find by meaning's fields were each of a
/// height and a size of their own, beside a filter of another again.
fn side_field<'a>(
    input: iced::widget::TextInput<'a, Message>,
    value: &str,
    name: &str,
) -> Element<'a, Message> {
    let field = container(super::jump::field_named(
        ts::field_in(
            input.style(theme::bare_input),
            FILTER_H - 2.0,
            ts::INTER,
            FIELD_SIZE,
        ),
        name,
    ))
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

/// [`filter_field`] alone, with no room round it: for a row that sets it
/// beside something of its own (History's Refresh). Inside that room as
/// well, History's filter stood 10 in from the switch under it, and its
/// Refresh 6 below the field's middle.
pub(crate) fn filter_box<'a>(
    placeholder: &'a str,
    value: &'a str,
    id: Option<iced::widget::Id>,
    on_input: fn(String) -> Message,
    on_submit: Option<Message>,
    escaped: Message,
    down: Option<Message>,
) -> Element<'a, Message> {
    marked_box(
        (Glyph::Filter, tr!("Clear filter")),
        placeholder,
        value,
        id,
        on_input,
        on_submit,
        escaped,
        down,
    )
}

/// [`filter_box`] for a search — a list where something is looked up, what
/// is found set best first, not one read through and narrowed (the
/// Glossary's): Search's mark before it, and its × clears a search.
pub(crate) fn search_box<'a>(
    placeholder: &'a str,
    value: &'a str,
    id: Option<iced::widget::Id>,
    on_input: fn(String) -> Message,
    on_submit: Option<Message>,
    escaped: Message,
    down: Option<Message>,
) -> Element<'a, Message> {
    marked_box(
        (Glyph::Search, tr!("Clear search")),
        placeholder,
        value,
        id,
        on_input,
        on_submit,
        escaped,
        down,
    )
}

/// A [`filter_box`] or a [`search_box`]: the field under its mark, its ×
/// saying what it clears.
#[allow(clippy::too_many_arguments)]
fn marked_box<'a>(
    (mark, clears): (Glyph, &'a str),
    placeholder: &'a str,
    value: &'a str,
    id: Option<iced::widget::Id>,
    on_input: fn(String) -> Message,
    on_submit: Option<Message>,
    escaped: Message,
    down: Option<Message>,
) -> Element<'a, Message> {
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
        glyph::icon(mark, theme::dim(), 13.0),
        super::jump::field_named(
            ts::field_in(input, FILTER_H - 2.0, ts::INTER, FIELD_SIZE),
            placeholder,
        ),
    ]
    .spacing(8)
    .height(Fill)
    .align_y(iced::Center);
    if !value.is_empty() {
        field = field.push(super::chrome::remove_button(
            clears,
            on_input(String::new()),
        ));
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
    .on_down(down)
    .into()
}
