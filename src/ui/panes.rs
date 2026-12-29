//! Code/markdown panes, time-travel & diff views, outline, find bar.

use super::*;
use crate::app::debug::has_debugger;
// Explicit macro imports shadow the glob from `super`, disambiguating
// iced's column!/row! from the prelude macros of the same name.
use iced::widget::{column, row};

pub(crate) fn editor_shell(inner: Element<'_, Message>) -> Element<'_, Message> {
    container(inner)
        .width(Fill)
        .height(Fill)
        .style(theme::on_sheet)
        .into()
}

/// One code pane.
///
/// Its skeleton is fixed — `column![header slot, find slot, content]` —
/// whatever is showing, so opening the find bar or splitting the view never
/// moves the content to another position in the widget tree. (Both used to:
/// the find bar wrapped the content in a new `Stack` and the split header
/// pushed it down a slot, and either rebuilt the code view's scrollable at the
/// top of the file.)
pub(crate) fn pane_view(app: &App, pane: usize) -> Element<'_, Message> {
    let time_travel = time_travel_on_screen(app).filter(|_| pane == app.proj.active);
    let content: Element<'_, Message> = match (time_travel, &app.proj.panes[pane]) {
        // Time Travel takes over the active pane (its own read-only view). The
        // live viewer is the fallback so the code stays visible while the first
        // historical revision loads (no blank "flash" on entry).
        (Some(tt), live) => time_travel_view(app, tt, live.as_ref()),
        (None, Some(v)) => {
            // The diff view replaces the code of the active pane's file.
            if pane == app.proj.active
                && let Some(d) = &app.proj.diff
                && d.abs == v.abs
            {
                diff_view(app, pane, d)
            } else if v.awaits_data() {
                // What it is shown as is known in a moment: its text, drawn
                // until then, came and went.
                space().width(Fill).height(Fill).into()
            } else if v.awaits_page() {
                // Read as its page, which is there in a moment.
                super::late::working(&v.abs)
            } else if let Some(data) = v.shows_data() {
                // Rows and columns, or a tree of what it holds.
                super::data::data_pane(app, pane, v, data)
            } else if let Some(doc) = v.shows_cells().map(|d| d.as_ref()) {
                // A Jupyter notebook renders as its native cell view; read
                // as its script, it is code like any file's.
                notebook_pane(app, pane, v, doc)
            } else if let Some(md) = v.md.as_ref().filter(|_| !v.show_source) {
                // A markdown file renders as a document; a toggle in the
                // breadcrumb switches to the raw source.
                markdown_pane(app, pane, v, md)
            } else if let Some(media) = &v.media {
                // A file that is no text: a picture, a PDF's pages, or the
                // word for what nothing is drawn of.
                super::media::media_pane(app, pane, v, media)
            } else if v.source.is_empty() {
                // A file with nothing in it says so: it opened as a blank
                // pane, with no line number, read as one still loading.
                mouse_area(empty_state(
                    Glyph::Note,
                    tr!("This File Is Empty"),
                    "",
                    None,
                ))
                .on_press(Message::Editor(EditorMsg::PaneFocused(pane)))
                .into()
            } else {
                code_pane(app, pane, v)
            }
        }
        // A folder with no file Clew reads: there is no tree to pick from,
        // so it is not "No File Open" that is the news here. Said as every
        // empty place is, with no button to another folder under it.
        // (The tree as the Files view shows it: with what the project
        // leaves out in it, there are rows to pick from.)
        (None, None)
            if app.proj.project.as_ref().is_some_and(|p| {
                let tree = app.files_tree().unwrap_or(&p.tree);
                tree.dirs.is_empty() && tree.files.is_empty()
            }) =>
        {
            mouse_area(empty_state(
                Glyph::Folder,
                tr!("Nothing Here to Read"),
                "",
                None,
            ))
            .on_press(Message::Editor(EditorMsg::PaneFocused(pane)))
            .into()
        }
        (None, None) => mouse_area(empty_state(Glyph::Note, tr!("No File Open"), "", None))
            .on_press(Message::Editor(EditorMsg::PaneFocused(pane)))
            .into(),
    };

    // The find bar stands over the active pane's code, in a row of its own:
    // floated over the code, it hid the lines under it — the file's first
    // ones, and a match scrolled to the top of the view.
    // Not over what stands in the code's place — a past revision, the
    // diff: it searches the code, which is not what is shown.
    let diffing = pane == app.proj.active && diff_on_screen(app);
    let find: Element<'_, Message> =
        if app.proj.find.open && pane == app.proj.active && time_travel.is_none() && !diffing {
            find_bar(app)
        } else {
            slot()
        };
    let header: Element<'_, Message> = if app.proj.split {
        pane_header(app, pane)
    } else {
        slot()
    };
    // What is read here takes the keys as a whole, by a code of jump
    // mode's: a file's code or page, and, of two panes, an empty one too —
    // it is the one read in then.
    let content = if app.proj.panes[pane].is_some() || app.proj.split {
        super::jump::panel(content, Message::Editor(EditorMsg::PaneKeys(pane)))
    } else {
        content
    };
    column![header, find, editor_shell(content)]
        .width(Fill)
        .height(Fill)
        .into()
}

/// What `pane`, showing `abs` — as code, a rendered document, a notebook or
/// a diff — reports of the reader's own scrolling ([`reader_scroll()`]):
/// `ReaderScrolled`, while a walkthrough step waits to settle in `abs` and
/// the scroll would still supersede it. That is all it is for, so the rest
/// of the time nothing is watched, and a scroll costs no message.
pub(crate) fn reader_scroll_report(
    app: &App,
    pane: usize,
    abs: &std::path::Path,
) -> Option<Message> {
    app.proj
        .walk
        .waits_in(abs)
        .then_some(Message::Editor(EditorMsg::ReaderScrolled(pane)))
}

// ------------------------------------------------------------- time travel

/// The time-travel session, when it is on screen: it takes over the active
/// pane while that pane shows the session's file, and nothing covers the
/// panes ([`pane_cover`]). A session outlives both — the reader focuses the
/// other half of a split, or opens the overview — and shows again once its
/// file does; meanwhile what the reader sees is something else. The view
/// ([`pane_view`]) and whatever acts for the reader on the view — the keys
/// (`App::handle_key`), the copy, the status bar — go through this one
/// choice, so a session off screen never takes a key meant for what is on it.
pub(crate) fn time_travel_on_screen(app: &App) -> Option<&TimeTravel> {
    let tt = app.proj.time_travel.as_ref()?;
    let shown = pane_cover(app).is_none() && app.active_viewer().is_some_and(|v| v.abs == tt.abs);
    shown.then_some(tt)
}

/// Whether the diff is on screen: over the code of the active pane's file,
/// with no page over the panes and no past revision in its place. What acts
/// for the reader on it — the keys, the find bar — goes by this.
pub(crate) fn diff_on_screen(app: &App) -> bool {
    pane_cover(app).is_none()
        && time_travel_on_screen(app).is_none()
        && app
            .proj
            .diff
            .as_ref()
            .is_some_and(|d| app.active_viewer().is_some_and(|v| v.abs == d.abs))
}

/// Whether code is what the active pane shows: a file's, or a past
/// revision's, and not the diff, a notebook's cells, a page of Markdown, a
/// picture, data, or a page over the panes ([`pane_view`]'s own choice).
pub(crate) fn code_on_screen(app: &App) -> bool {
    if time_travel_on_screen(app).is_some() {
        return true;
    }
    pane_cover(app).is_none()
        && !diff_on_screen(app)
        && app
            .active_viewer()
            .is_some_and(|v| v.reads_as_code() && !v.source.is_empty())
}

/// The pane the time-travel session is drawn in — the active one, while the
/// session is on screen ([`time_travel_on_screen`]) — and `None` while it is
/// off screen, where no pane shows it.
pub(crate) fn time_travel_pane(app: &App) -> Option<usize> {
    time_travel_on_screen(app).map(|_| app.proj.active)
}

/// The git time-travel view: a commit banner on top, the historical (read-only)
/// code in the middle, and a timeline scrubber at the bottom. `live` is the
/// pane's current viewer, shown until the first historical revision loads.
pub(crate) fn time_travel_view<'a>(
    app: &'a App,
    tt: &'a TimeTravel,
    live: Option<&'a Viewer>,
) -> Element<'a, Message> {
    let commit = tt.commits.get(tt.idx);
    // The historical viewer once ready; otherwise the live one so the code area
    // never goes blank on entry.
    let code: Element<'a, Message> = match tt.viewer.as_ref().or(live) {
        Some(hv) => time_travel_code(app, tt, hv),
        None => center(super::late::working("time-travel")).into(),
    };
    // What is read — the commit's "what & why", the block's story — under
    // the code and over the scrubber that asks for it, in a slot that is
    // always there: the code keeps its place, in the tree and on screen.
    // Ahead of the code, the story moved the historical view's scrollable
    // down a position, iced rebuilt it at the top, and its scroll report
    // overwrote where the reader was; under the commit's subject, an answer
    // pushed the code down by its own height, at one commit and not the
    // next.
    let clear = time_travel_bar_clear(app);
    let reading = time_travel_reading(app, tt, clear).unwrap_or_else(slot);
    column![
        time_travel_banner(&app.proj.faces, commit),
        container(code).width(Fill).height(Fill),
        reading,
        time_travel_bar(tt, clear, pane_width(app) - clear),
    ]
    .width(Fill)
    .height(Fill)
    .into()
}

/// "Settings", where a failure says what to check there: Settings opened
/// at `field`, the keys in it, as the status bar's own Settings does.
pub(crate) fn settings_fix_button<'a>(field: crate::app::state::LlmField) -> Element<'a, Message> {
    // In the accent, as Try again beside it: in the body's colour it read
    // as words, not as a way to the setting.
    button(text(tr!("Settings")).size(ts::SMALL).color(theme::accent()))
        .style(theme::toolbar_button)
        .padding([2, 8])
        .on_press(super::heard::said(
            tr!("Settings"),
            Message::Settings(crate::SettingsMsg::Fix(field)),
        ))
        .into()
}

/// The commit banner: its sha, who made it — their face before their name
/// — and when, and its subject. As tall at every commit: "What & why?"
/// stood under the subject, and its answer there (`time_travel_reading`
/// has it now).
pub(crate) fn time_travel_banner<'a>(
    faces: &crate::app::faces::Faces,
    commit: Option<&'a crate::git::HistCommit>,
) -> Element<'a, Message> {
    // No Exit of its own: the Time Travel button over the file, lit while
    // this shows, turns it off, as Esc does.
    let Some(c) = commit else {
        let head = row![
            glyph::icon(Glyph::TimeTravel, theme::accent(), 15.0),
            text(tr!("Time Travel")).size(ts::BODY).color(theme::fg()),
        ]
        .spacing(8)
        .align_y(iced::Center);
        return container(head)
            .padding([7, 12])
            .width(Fill)
            .style(theme::pane_header)
            .into();
    };

    let short = short_sha(&c.sha);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let head = row![
        glyph::icon(Glyph::TimeTravel, theme::accent(), 15.0),
        text(short)
            .size(ts::BODY)
            .color(theme::accent())
            .font(crate::fonts::CODE),
        row![
            super::face::face(faces, &c.author, super::face::FACE),
            text(c.author.clone()).size(ts::SMALL).color(theme::dim()),
        ]
        .spacing(super::face::FACE_GAP)
        .align_y(iced::Center),
        text(crate::i18n::ago(c.time, now))
            .size(ts::SMALL)
            .color(theme::dim())
            .wrapping(Wrapping::None),
    ]
    .spacing(10)
    .align_y(iced::Center)
    // (Under a name that fills the line of a narrow pane: beside it, the
    // time had no room, and was set a letter to a line.)
    .wrap()
    .vertical_spacing(2);

    let subject = text(c.subject.clone())
        .size(ts::BODY)
        .color(theme::fg())
        .wrapping(Wrapping::Word);

    container(column![head, subject].spacing(5))
        .padding([7, 12])
        .width(Fill)
        .style(theme::pane_header)
        .into()
}

/// The historical code — a read-only code view of the file at this revision,
/// with the commit's added/changed lines marked in the gutter.
pub(crate) fn time_travel_code<'a>(
    app: &'a App,
    tt: &'a TimeTravel,
    hv: &'a Viewer,
) -> Element<'a, Message> {
    let lh = app.line_height();
    // The top row as shown: no further down than the view can scroll (a
    // jump's offset past it is drawn at the most), or the sticky band named
    // a function well below the top line in view.
    let row0 = (tt.scroll_y.min(hv.most_scroll(lh)).max(0.0) / lh) as usize;
    let sticky = hv.sticky_at_row(row0);
    // Read-only, but clicking still places a caret and dragging selects (for
    // reading / copying). Right-click has no menu in a historical view.
    let code = CodeView::new(
        &hv.lines,
        hv.max_cols,
        app.font_size,
        lh,
        theme::code_fg(),
        |(line, col)| Message::TimeTravel(TimeTravelMsg::SelectStart { line, col }),
        |(line, col)| Message::TimeTravel(TimeTravelMsg::SelectDrag { line, col }),
        |_, _| Message::Noop,
    )
    .on_drag_scroll({
        let pane = app.proj.active;
        move |by| Message::Editor(EditorMsg::DragScrolled { pane, by })
    })
    .generation(hv.generation())
    .lines_generation(hv.lines_generation())
    .cursor(hv.caret)
    .selection(hv.selection_ordered())
    .sticky(sticky)
    .folds(hv.visible_rows(), &hv.fold_header_set, &hv.collapsed)
    .indent_guides(app.show_indent_guides)
    .git_gutter(hv.git.as_deref());
    // The live pane's scroll id, so the scroll operations aimed at the active
    // pane reach this view too. An id does not carry widget state across the
    // enter/exit swap — this scrollable sits elsewhere in the tree than the
    // live one, so iced builds it fresh — which is why entering and leaving
    // re-issue `scroll_to` from `TimeTravel::scroll_y` / `Viewer::scroll_y`.
    scrollable(code)
        .id(code_scroll_id(app.proj.active))
        .on_scroll(|v| Message::TimeTravel(TimeTravelMsg::Scrolled(v)))
        .direction(both_scroll())
        .style(theme::overlay_scrollbar)
        .width(Fill)
        .height(Fill)
        .into()
}

/// The timeline scrubber: older/newer steps, a slider, position, the scope
/// toggle, and the two readings asked for from it — What & Why of the commit
/// on screen, Story of the block followed.
///
/// How much of Time Travel's bar, from its right, the Ask card covers in
/// its corner: kept clear, so Newer and the commit count stay in reach.
pub(crate) fn time_travel_bar_clear(app: &App) -> f32 {
    let margin = if right_panel_shown(app) {
        margin_w(app)
    } else {
        0.0
    };
    let below = if app.show_bottom {
        app.bottom_shown_height()
    } else {
        0.0
    };
    // The bar's own right edge: the sheet's, or — in a split, where the
    // left half may hold the session — that half's. Measured from the
    // window's edge, a card nowhere near the left half took its slider.
    let right = super::sheet::sheet_content_right(app.window_width) - margin;
    let right = if app.proj.split && app.proj.active == 0 {
        let left = super::sheet::sheet_content_left(app);
        left + ((right - left - 1.0) / 2.0).max(0.0)
    } else {
        right
    };
    super::askfloat::card_reach(app, right, app.window_height - super::STATUSBAR_H - below)
}

/// How wide a pane of the code is: the sheet's content, or half of it in
/// a split.
pub(crate) fn pane_width(app: &App) -> f32 {
    let margin = if right_panel_shown(app) {
        margin_w(app)
    } else {
        0.0
    };
    let whole = (super::sheet::sheet_room(app) - margin).max(0.0);
    if app.proj.split {
        ((whole - 1.0) / 2.0).max(0.0)
    } else {
        whole
    }
}

/// The room the scrubber says its scope in full in ("Scope: whole file"):
/// in less — half a split, the Ask card over its corner — the scope goes by
/// its name alone, or the slider had nothing left.
const BAR_ROOMY: f32 = 640.0;

/// How one of the scrubber's two reading words stands.
enum Word {
    Rest,
    /// Its reading shows under the code.
    Lit,
    /// Being written: its sparkle turns, and there is nothing to press.
    Busy,
    /// Nothing to ask for here (the whole file has no story).
    Faded,
}

/// One of the scrubber's two readings — What & Why, Story — as its words:
/// in the same place and as wide in every state, so nothing before it
/// moves.
fn reading_word<'a>(label: &'static str, state: Word, msg: TimeTravelMsg) -> Element<'a, Message> {
    // On the baseline of the count before them, which stands level with
    // its arrow (`chrome::level_text`).
    use super::toolbar::{ai_words_busy_level, ai_words_level};
    let lit = matches!(state, Word::Lit);
    match state {
        Word::Busy => container(ai_words_busy_level(label, ts::SMALL))
            .padding([2, 8])
            .into(),
        Word::Faded => container(ai_words_level(label, ts::SMALL, theme::dim()))
            .padding([2, 8])
            .into(),
        Word::Rest | Word::Lit => button(ai_words_level(
            label,
            ts::SMALL,
            if lit { theme::fg() } else { theme::accent() },
        ))
        // Lit as the tools over the file are, in the bar's own corners.
        .style(move |t, status| {
            let mut style = theme::toolbar_button(t, status);
            if lit {
                style.background = theme::icon_button(true)(t, status).background;
            }
            style
        })
        .padding([2, 8])
        .on_press(super::heard::said(label, Message::TimeTravel(msg)))
        .into(),
    }
}

pub(crate) fn time_travel_bar(tt: &TimeTravel, clear: f32, room: f32) -> Element<'_, Message> {
    let n = tt.commits.len();
    let last = n.saturating_sub(1);
    // `then` (lazy) — not `then_some` — so `idx - 1` isn't evaluated (underflowing
    // usize) when idx is 0.
    let older = (tt.idx < last).then(|| {
        super::heard::said(
            tr!("Older"),
            Message::TimeTravel(TimeTravelMsg::Goto(tt.idx + 1)),
        )
    });
    let newer = (tt.idx > 0).then(|| {
        super::heard::said(
            tr!("Newer"),
            Message::TimeTravel(TimeTravelMsg::Goto(tt.idx - 1)),
        )
    });
    let step = |g: Glyph, msg: Option<Message>| {
        let on = msg.is_some();
        let mut b = button(glyph::icon(
            g,
            if on { theme::fg() } else { theme::dim() },
            15.0,
        ))
        .style(theme::toolbar_button)
        .padding([2, 8]);
        if let Some(m) = msg {
            b = b.on_press(m);
        }
        b
    };
    // Slider: left = oldest, right = newest; position = last - idx.
    let sl = slider(0.0..=last.max(1) as f32, (last - tt.idx) as f32, move |v| {
        let p = (v.round() as usize).min(last);
        Message::TimeTravel(TimeTravelMsg::Goto(last - p))
    })
    .step(1.0)
    .width(Fill);

    // Named as code reads: "checkout()", "class Order" — not "fn checkout".
    // A document's passage by its name alone.
    let scope_label = match &tt.scope {
        TimeScope::Symbol { name, kind, .. } => match kind.as_str() {
            kind if clew_core::passages::is_passage(kind) => name.clone(),
            "function" | "method" => crate::app::explain::called_said(&tt.abs, name),
            _ => format!("{kind} {name}"),
        },
        TimeScope::File => tr!("whole file").to_string(),
    };
    // Clicking toggles between the whole file and the block under the caret.
    let scope_said = if room >= BAR_ROOMY {
        tr!("Scope: {scope}", scope = scope_label)
    } else {
        scope_label
    };
    let scope_btn = chrome_tip(
        button(
            super::chrome::level_text(format!("{scope_said}  ⇄"), ts::SMALL)
                .color(theme::fg_muted()),
        )
        .style(theme::toolbar_button)
        .padding([2, 8])
        .on_press(super::heard::said(
            tr!("Change Scope"),
            Message::TimeTravel(TimeTravelMsg::ToggleScope),
        )),
        if matches!(tt.scope, TimeScope::File) {
            tr!("Follow the Block at the Cursor")
        } else {
            tr!("Follow the Whole File")
        },
        None,
    );

    // The two readings, asked for and put away from here: What & Why of the
    // commit on screen, Story of the block followed. Lit while its reading
    // shows under the code, its sparkle turning while it is written, faded
    // where there is none to ask for. ("What & why?" stood under the
    // commit's subject; "Story" turned into "Hide Story", and was not there
    // at all in the whole file's scope.)
    let answered = tt
        .commits
        .get(tt.idx)
        .is_some_and(|c| matches!(tt.why.get(&c.sha), Some(Ok(_))));
    let why = reading_word(
        tr!("What & Why"),
        if tt.why_loading {
            Word::Busy
        } else if answered && tt.reading == crate::TimeReading::Why {
            Word::Lit
        } else {
            Word::Rest
        },
        TimeTravelMsg::Why,
    );
    let story = reading_word(
        tr!("Story"),
        if matches!(tt.scope, TimeScope::File) {
            Word::Faded
        } else if tt.story_loading {
            Word::Busy
        } else if tt.story.is_some() && tt.reading == crate::TimeReading::Story {
            Word::Lit
        } else {
            Word::Rest
        },
        TimeTravelMsg::Story,
    );

    container(
        row![
            chrome_tip(
                step(Glyph::ArrowLeft, older),
                tr!("Older Commit"),
                Some(crate::keymap::local_keys("⌘←"))
            ),
            sl,
            chrome_tip(
                step(Glyph::ArrowRight, newer),
                tr!("Newer Commit"),
                Some(crate::keymap::local_keys("⌘→"))
            ),
            // As wide as it reads at the last commit: scrubbing past the
            // tenth moved the arrow before it and the slider's end. Counted
            // as the slider runs, from the oldest: it counted from the
            // newest, down as the slider went up.
            {
                let said = super::chrome::nth_of(n - tt.idx, n);
                super::steady::slot(
                    super::chrome::level_text(said.clone(), ts::SMALL).color(theme::dim()),
                    &said,
                    &[&super::chrome::nth_of(n, n)],
                    ts::SMALL,
                )
            },
            space().width(16),
            scope_btn,
            why,
            story,
        ]
        .spacing(10)
        .align_y(iced::Center),
    )
    .padding(Padding {
        top: 5.0,
        right: 12.0 + clear,
        bottom: 5.0,
        left: 12.0,
    })
    .width(Fill)
    .style(theme::time_travel_bar)
    .into()
}

/// How tall a reading under the code grows before it scrolls.
const READING_MAX: f32 = 220.0;

/// What is read under a past revision — the "what & why" of the commit on
/// screen, or the story of the block followed — between the code and the
/// scrubber whose words ask for it. As tall as its words, to
/// [`READING_MAX`]; `clear` of the Ask card over the pane's corner, as the
/// scrubber is. `None` with nothing to read: none asked for, or none written
/// for this commit.
pub(crate) fn time_travel_reading<'a>(
    app: &'a App,
    tt: &'a TimeTravel,
    clear: f32,
) -> Option<Element<'a, Message>> {
    // Its × the one every strip by the code has, named: not the panel's
    // Close, whose Esc here leaves Time Travel, reading and all.
    let hide = |name: &'a str| {
        super::chrome::remove_button(name, Message::TimeTravel(TimeTravelMsg::HideReading))
    };
    // Scrolled past its height, the bar clear of the words.
    fn read<'a>(words: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
        container(
            scrollable(
                container(words)
                    .width(Fill)
                    .padding(iced::padding::right(super::chrome::BAR_GUTTER)),
            )
            .direction(thin_scroll())
            .style(theme::overlay_scrollbar),
        )
        .width(Fill)
        .max_height(READING_MAX)
        .into()
    }
    let (words, hide): (Element<'a, Message>, Element<'a, Message>) = match tt.reading {
        crate::TimeReading::None => return None,
        crate::TimeReading::Why => {
            let c = tt.commits.get(tt.idx)?;
            match tt.why.get(&c.sha)? {
                // Plain text: a model's code marks would show as they are.
                Ok(w) => (
                    read(
                        text(strip_backticks(w))
                            .size(ts::BODY)
                            .color(theme::fg())
                            .wrapping(Wrapping::Word),
                    ),
                    hide(tr!("Hide What & Why")),
                ),
                // Failed: why, where it was asked for, and a way to ask
                // again.
                Err(why) => {
                    let again = button(super::toolbar::ai_words(
                        tr!("Try Again"),
                        ts::SMALL,
                        theme::accent(),
                    ))
                    .style(theme::toolbar_button)
                    .padding([2, 8])
                    .on_press(super::heard::said(
                        tr!("Try Again"),
                        Message::TimeTravel(TimeTravelMsg::Why),
                    ));
                    let mut row = row![
                        text(tr!(
                            "Couldn't summarize: {error}",
                            error = crate::app::tasks::ai_reason(why)
                        ))
                        .size(ts::SMALL)
                        .color(theme::danger())
                        .wrapping(Wrapping::Word)
                        .width(Fill),
                        again,
                    ]
                    .spacing(8)
                    .align_y(iced::Center);
                    // Where it points at a setting (the base URL, the
                    // key), the way there.
                    if let Some(field) = crate::app::tasks::setting_to_fix(why) {
                        row = row.push(settings_fix_button(field));
                    }
                    (row.width(Fill).into(), hide(tr!("Hide What & Why")))
                }
            }
        }
        crate::TimeReading::Story => {
            let story = tt.story.as_ref()?;
            (
                read(
                    Column::with_children(render_prepared(app, story))
                        .spacing(8)
                        .width(Fill),
                ),
                hide(tr!("Hide Story")),
            )
        }
    };
    Some(
        container(row![words, hide].spacing(8).align_y(iced::Top))
            .padding(Padding {
                top: 8.0,
                right: 12.0 + clear,
                bottom: 8.0,
                left: 12.0,
            })
            .width(Fill)
            .style(theme::pane_header)
            .into(),
    )
}

/// The unified diff of the active file versus `HEAD`, colored by line kind,
/// in `pane` (the active one).
pub(crate) fn diff_view<'a>(
    app: &'a App,
    pane: usize,
    d: &'a crate::DiffState,
) -> Element<'a, Message> {
    use crate::git::DiffKind;

    // No band over it ("src/lib.rs: changes since the last commit", and a
    // ×): the file is named in the header over it, where Diff is lit and,
    // pressed again, puts it away — as Esc does.
    //
    // No line to show — nothing changed since the last commit, or only the
    // file's mode: said in the view's middle, as every page with nothing on
    // it says so. (A sentence and a button to Time Travel stood here; a
    // mode change drew a blank.)
    if d.runs.is_empty() {
        return mouse_area(empty_state(Glyph::Diff, tr!("No Changes"), "", None))
            .on_press(Message::Editor(EditorMsg::PaneFocused(pane)))
            .into();
    }

    // Size every run to the widest line so the color tints span the full
    // content width and long lines become reachable via horizontal scroll —
    // measured, not guessed: the real monospace advance, and the columns the
    // widest line is drawn in (counted once, when the diff arrived — see
    // `DiffState::new` — not per repaint). Never narrower than the pane: a
    // diff of short lines tinted its added lines and hunk headers only as
    // far as its longest line, a third of the way across.
    let advance = mono_advance(app.font_size);
    // The numbers' columns: the widest number, before and after, a space
    // between — then the mark (+, −) of what happened to the line.
    let gutter_cols = d
        .runs
        .iter()
        .find(|r| r.kind != DiffKind::Hunk)
        .and_then(|r| r.gutter.lines().next())
        .map_or(0, |g| g.chars().count());
    let gutter_w = (gutter_cols as f32 + 1.0) * advance + DIFF_PAD_LEFT;
    let mark_w = 2.0 * advance;
    let content_width =
        row_width(d.max_cols, advance, DIFF_PAD_LEFT + DIFF_PAD_RIGHT) + gutter_w + mark_w;
    let body = iced::widget::responsive(move |size| {
        let run_width = diff_run_width(content_width, size.width);
        // One text block per run of same-kind lines rather than a widget per
        // line: the same picture (runs stack with no gap) at a fraction of the
        // layout work on a long diff — prepared once, borrowed here.
        let mut rows: Vec<Element<'a, Message>> = Vec::new();
        let code_text = |t: &'a str, color: iced::Color| {
            text(t)
                .font(crate::fonts::CODE)
                .size(app.font_size)
                .color(color)
                .wrapping(Wrapping::None)
        };
        // Where a hunk is, lines hidden before it: a quiet line naming the
        // place, not git's `@@ -12,7 +12,9 @@`.
        let hidden = |said: &'a str| -> Element<'a, Message> {
            container(code_text(said, theme::dim()))
                .width(Length::Fixed(run_width))
                .padding(Padding {
                    top: 6.0,
                    right: DIFF_PAD_RIGHT,
                    bottom: 2.0,
                    left: gutter_w + mark_w,
                })
                .style(|_: &iced::Theme| container::Style {
                    background: Some(theme::with_alpha(theme::accent(), 0.06).into()),
                    ..container::Style::default()
                })
                .into()
        };
        for run in &d.runs {
            if run.kind == DiffKind::Hunk {
                rows.push(hidden(run.text.as_str()));
                continue;
            }
            let (bg, mark_color) = match run.kind {
                DiffKind::Add => (
                    Some(theme::with_alpha(theme::success(), 0.14)),
                    theme::success(),
                ),
                DiffKind::Remove => (
                    Some(theme::with_alpha(theme::danger(), 0.14)),
                    theme::danger(),
                ),
                _ => (None, theme::dim()),
            };
            // The code, coloured as the editor colours it.
            let spans: Vec<iced::widget::text::Span<'a, Message>> = run
                .spans
                .iter()
                .map(|(t, style)| {
                    iced::widget::span(t.as_str())
                        .color(
                            style
                                .and_then(crate::highlight::style_color)
                                .unwrap_or(theme::code_fg()),
                        )
                        .font(crate::fonts::CODE)
                        .size(app.font_size)
                })
                .collect();
            let line = row![
                container(code_text(run.gutter.as_str(), theme::dim()))
                    .width(Length::Fixed(gutter_w))
                    .padding(Padding {
                        left: DIFF_PAD_LEFT,
                        ..Padding::ZERO
                    }),
                container(code_text(run.marks.as_str(), mark_color)).width(Length::Fixed(mark_w)),
                iced::widget::rich_text(spans).wrapping(Wrapping::None),
            ];
            let mut cell = container(line)
                .width(Length::Fixed(run_width))
                .padding(Padding {
                    top: 0.0,
                    right: DIFF_PAD_RIGHT,
                    bottom: 0.0,
                    left: 0.0,
                });
            if let Some(bg) = bg {
                cell = cell.style(move |_: &iced::Theme| container::Style {
                    background: Some(bg.into()),
                    ..container::Style::default()
                });
            }
            rows.push(cell.into());
        }
        // The file goes on after its last change: the lines after it were
        // hidden with no mark, where a `⋯` stood over line 1 instead.
        if let Some(tail) = d
            .tail_said
            .as_deref()
            .filter(|_| d.lines.len() <= MAX_DIFF_ROWS)
        {
            rows.push(hidden(tail));
        }
        if d.lines.len() > MAX_DIFF_ROWS {
            rows.push(
                text(trn!(
                    "… 1 more line",
                    "… {n} more lines",
                    d.lines.len() - MAX_DIFF_ROWS
                ))
                .size(ts::SMALL)
                .color(theme::dim())
                .into(),
            );
        }

        // A walkthrough step can open its file here — the diff stays on for
        // the file it was asked for — so the reader's scroll counts here as
        // in the code this stands in for.
        reader_scroll(
            // The bar's room under the last line, as over the first.
            scrollable(Column::with_children(rows).padding(Padding {
                top: 4.0,
                bottom: super::chrome::BAR_GUTTER,
                ..Padding::ZERO
            }))
            .id(super::diff_scroll_id())
            .direction(both_scroll())
            .style(theme::overlay_scrollbar)
            .width(Fill)
            .height(Fill),
            reader_scroll_report(app, pane, &d.abs),
        )
    });

    body.into()
}

/// The width of a diff row: the widest line's (`content`), or the pane's
/// (`visible`) when the lines are all shorter, so a row's tint spans it.
pub(crate) fn diff_run_width(content: f32, visible: f32) -> f32 {
    content.max(visible)
}

/// The most diff lines the view renders (the rest are summarized).
pub(crate) const MAX_DIFF_ROWS: usize = 8000;
/// Horizontal padding of a diff row.
const DIFF_PAD_LEFT: f32 = 10.0;
const DIFF_PAD_RIGHT: f32 = 8.0;
/// Columns a tab advances in the reader (the highlighter expands tabs to this
/// many spaces, so the diff draws them the same way).
pub(crate) const TAB_COLS: usize = 4;

/// A diff line as the view draws it: tabs expanded like the code view's, and a
/// blank line kept one space wide so it does not collapse.
pub(crate) fn diff_display_text(line: &str) -> String {
    // In order, as the code view draws it (`highlight::line_in_order`): a
    // direction control in a changed line reordered it here.
    let shown = crate::highlight::line_in_order(line);
    if shown.is_empty() {
        " ".to_string()
    } else {
        shown.replace('\t', &" ".repeat(TAB_COLS))
    }
}

/// Monospace columns `line` occupies once drawn: tabs as [`TAB_COLS`], wide
/// glyphs (CJK, emoji) as two, zero-width marks as none.
pub(crate) fn display_cols(line: &str) -> usize {
    use unicode_width::UnicodeWidthChar;
    line.chars()
        .map(|c| match c {
            '\t' => TAB_COLS,
            c => c.width().unwrap_or(0),
        })
        .sum()
}

/// Width of a diff row wide enough for every line: the widest line's `cols`
/// (plus one of slack) at `advance` px each, and the row's padding.
pub(crate) fn row_width(cols: usize, advance: f32, padding: f32) -> f32 {
    (cols as f32 + 1.0) * advance + padding
}

/// Advance of one monospace glyph at `size`, measured by the same text engine
/// the renderer shapes with (the diff used to assume 0.6em). Memoized per size,
/// as the view asks on every repaint.
pub(crate) fn mono_advance(size: f32) -> f32 {
    thread_local! {
        static MEMO: std::cell::Cell<Option<(u32, f32)>> = const { std::cell::Cell::new(None) };
    }
    if let Some((bits, w)) = MEMO.get()
        && bits == size.to_bits()
    {
        return w;
    }
    let w = measured_mono_advance(size).unwrap_or(size * 0.6);
    MEMO.set(Some((size.to_bits(), w)));
    w
}

/// One monospace glyph's advance at `size` as the text engine shapes it, or
/// `None` when it measured nothing (no monospace face at all) — the case
/// [`mono_advance`] falls back to 0.6 em for.
pub(crate) fn measured_mono_advance(size: f32) -> Option<f32> {
    use iced::advanced::text::{self, Paragraph as _};
    let sample = <iced::Renderer as text::Renderer>::Paragraph::with_text(text::Text {
        content: "0",
        bounds: iced::Size::INFINITE,
        size: size.into(),
        line_height: text::LineHeight::Absolute(size.into()),
        font: crate::fonts::CODE,
        align_x: text::Alignment::Left,
        align_y: iced::alignment::Vertical::Top,
        shaping: text::Shaping::Basic,
        wrapping: text::Wrapping::None,
    });
    Some(sample.min_bounds().width).filter(|w| *w > 0.0)
}

pub(crate) fn find_bar(app: &App) -> Element<'_, Message> {
    let count = if app.proj.find.query.is_empty() {
        String::new()
    } else if app.proj.find.matches.is_empty() {
        super::chrome::nth_of(0, 0)
    } else {
        super::chrome::nth_of(app.proj.find.current + 1, app.proj.find.matches.len())
    };

    let find = &app.proj.find;
    // Set as the sidebar's search is (`sidebar::search_box`): what is typed
    // at the inputs' size in the chrome's well, Search's mark before it,
    // its edge lit while it holds something and while it has the keyboard.
    // It stood a size of its own, 25 tall, no mark, beside a field of
    // another again.
    let input = text_input(tr!("Find in File"), &find.query)
        .style(theme::bare_input)
        .id(find_input_id())
        .on_input(|v| Message::Editor(EditorMsg::FindQueryChanged(v)))
        .on_submit(Message::Editor(EditorMsg::FindSubmitted));
    let field = row![
        glyph::icon(Glyph::Search, theme::dim(), 13.0),
        ts::field_in(input, FIND_FIELD_H - 2.0, ts::INTER, ts::BASE),
    ]
    .spacing(8)
    .height(Fill)
    .align_y(iced::Center);
    // A pattern that is not one is marked, as a field in error is.
    let lit = !find.query.is_empty();
    let invalid = find.invalid;
    // Escape in it does what it did — closes the bar — and nothing more.
    let input = super::escape_clears::EscapeClears::new(
        container(field)
            .width(FIND_FIELD_W)
            .height(Length::Fixed(FIND_FIELD_H))
            // The design's 10 inside its 1 px border, as the filter's.
            .padding([1, 11])
            .style(move |t: &iced::Theme| {
                let mut style = theme::field(lit)(t);
                if invalid {
                    style.border.color = theme::danger();
                }
                style
            }),
        Message::Noop,
    )
    .ringed(9.0);

    // Previous and next read as live while there is a match to go to — in
    // the grey of the × beside them — and as off, and are, while there is
    // none: dimmed. One grey for both, they looked off with 16 matches.
    // Each as tall as the × beside them (the panel's Close) and as wide as
    // a step is (`chrome::STEP_W`), the two against each other: one pair.
    // Each in the ×'s square, they stood 29 px apart, far further from each
    // other than from their count. Named with its key where the pointer
    // rests, as a bare icon is.
    let enter = if crate::keymap::MAC_KEYS {
        "↩"
    } else {
        "Enter"
    };
    let step = |g: Glyph, name: &'static str, keys: String, msg: Message| {
        super::chrome::step(
            g,
            name,
            Some(keys),
            super::chrome::CLOSE_SIDE,
            (!find.matches.is_empty()).then_some(msg),
        )
    };

    // Match case, whole word, regular expression: as project search has
    // them, and as it means them — off, the case matters only once the
    // query has a capital in it.
    let option = |label: &'static str, tip: &'static str, on: bool, opt: crate::SearchOpt| {
        super::toolbar::tip_at(
            button(container(text(label).size(ts::BODY).font(crate::fonts::CODE)).center(Fill))
                .style(theme::toggle(on))
                .padding(0)
                .width(Length::Fixed(FIND_OPTION_SIDE))
                .height(Length::Fixed(FIND_OPTION_SIDE))
                .on_press(super::heard::said(
                    tip,
                    Message::Editor(EditorMsg::FindToggle(opt)),
                )),
            tip,
            None,
            tooltip::Position::Bottom,
        )
    };
    let bar = container(
        row![
            input,
            option(
                "Aa",
                tr!("Match Case"),
                find.case_sensitive,
                crate::SearchOpt::Case
            ),
            option(
                "W",
                tr!("Whole Word"),
                find.whole_word,
                crate::SearchOpt::WholeWord
            ),
            option(
                ".*",
                tr!("Regular Expression"),
                find.regex,
                crate::SearchOpt::Regex
            ),
            // At the end of its slot, by the arrows it counts the steps of:
            // at its start, "1/3" stood beside ".*" and far from ‹ ›.
            super::chrome::level_text(count, ts::SMALL)
                .color(theme::dim())
                .width(FIND_COUNT_W)
                .align_x(iced::alignment::Horizontal::Right),
            row![
                step(
                    Glyph::ChevronLeft,
                    tr!("Previous Match"),
                    crate::keymap::local_keys(&format!("⇧{enter}")),
                    Message::Editor(EditorMsg::FindStep(-1))
                ),
                step(
                    Glyph::ChevronRight,
                    tr!("Next Match"),
                    enter.to_string(),
                    Message::Editor(EditorMsg::FindStep(1))
                ),
            ]
            .align_y(iced::Center),
            super::chrome::close_button(Message::Editor(EditorMsg::FindClosed)),
        ]
        .spacing(6)
        .align_y(iced::Center),
    )
    .padding(FIND_BAR_PAD)
    .style(theme::modal_panel);

    // At the right of its row over the code, on the sheet. Its panel takes
    // every press and hover over it, the count and the gaps between its
    // controls included.
    container(iced::widget::opaque(bar))
        .width(Fill)
        .align_x(iced::alignment::Horizontal::Right)
        .padding(Padding {
            top: FIND_BAR_ROOM,
            right: 16.0,
            bottom: FIND_BAR_ROOM,
            left: 0.0,
        })
        .style(theme::on_sheet)
        .into()
}

/// The side of each of the find bar's option toggles: as the sidebar
/// Search's (`sidebar::OPTION_SIDE`), the field's height beside them.
const FIND_OPTION_SIDE: f32 = 30.0;
/// The find bar's field: as tall as the sidebar's filter, and as wide as
/// it was before it had a mark, with room for the mark and the gap after
/// it added.
const FIND_FIELD_H: f32 = 30.0;
/// The room the find bar's panel keeps round its controls, and over and
/// under itself.
const FIND_BAR_PAD: f32 = 6.0;
const FIND_BAR_ROOM: f32 = 6.0;
const FIND_FIELD_W: f32 = 190.0 + 13.0 + 8.0;
/// The slot the find bar's count ("1/3") is set at the end of.
const FIND_COUNT_W: f32 = 46.0;

/// The room a split pane's tab keeps at each side of it in its strip, and
/// over and under it.
const PANE_TAB_INSET: f32 = 6.0;
const PANE_TAB_PAD_Y: f32 = 3.0;
/// The room between a tab's file name and its folder.
const PANE_TAB_WORDS_GAP: f32 = 6.0;
/// The least room a tab shows its file's folder in, cut from its start:
/// in less the folder gives way whole, rather than stand as a stub.
const PANE_TAB_FOLDER_MIN: f32 = 40.0;

/// The strip over each pane of a split: its file as a tab — its icon, its
/// name, its folder beside that, and the × that closes the pane, the other
/// staying — made as the bottom panel's tabs are
/// ([`super::chrome::closable_tab`]). The pane the keys go to has the
/// raised one; a press anywhere on the other's strip gives it them. (It
/// was the file's path in a band, lit in the accent where the keys went,
/// and the split had nothing on screen to close it.)
pub(crate) fn pane_header(app: &App, pane: usize) -> Element<'_, Message> {
    let active = app.proj.active == pane;
    let color = if active {
        theme::fg()
    } else {
        theme::fg_muted()
    };
    let rel = app.proj.panes[pane].as_ref().map(|v| v.rel.as_str());
    let (name, folder) = match rel {
        Some(rel) => match rel.rsplit_once('/') {
            Some((folder, name)) => (name, folder),
            None => (rel, ""),
        },
        // A pane with no file has its × and nothing to name: a dash
        // beside the × read as a window's two buttons.
        None => ("", ""),
    };
    // What the pane leaves the tab's words, its icon and × beside them:
    // the name first, cut at its end; the folder in what is left, cut from
    // its start, or not at all.
    let font = crate::fonts::UI;
    let room = (pane_width(app) - 2.0 * PANE_TAB_INSET - super::chrome::tab_chrome_w()).max(0.0);
    let shown_name = super::steady::cut(name, room, ts::SMALL, font);
    let left = room - super::steady::width_of(&shown_name, ts::SMALL, font) - PANE_TAB_WORDS_GAP;
    let shown_folder = if folder.is_empty() || left < PANE_TAB_FOLDER_MIN {
        String::new()
    } else {
        super::steady::elide_start(folder, ts::SMALL, font, left)
    };
    let whole = shown_name == name && shown_folder == folder;
    let icon: Element<'_, Message> = match rel {
        Some(_) => super::file_icon::file_icon(name, super::chrome::TAB_ICON, color),
        None => glyph::icon(Glyph::File, color, super::chrome::TAB_ICON),
    };
    let mut words = row![].spacing(PANE_TAB_WORDS_GAP).align_y(iced::Center);
    if !shown_name.is_empty() {
        words = words.push(
            text(crate::highlight::in_order(&shown_name).into_owned())
                .size(ts::SMALL)
                .color(color)
                .wrapping(Wrapping::None),
        );
    }
    if !shown_folder.is_empty() {
        words = words.push(
            text(crate::highlight::in_order(&shown_folder).into_owned())
                .size(ts::SMALL)
                .color(theme::dim())
                .wrapping(Wrapping::None),
        );
    }
    let tab = super::chrome::closable_tab(
        container(icon).center(super::chrome::TAB_ICON_BOX).into(),
        words.into(),
        // Said as it is read: by its file, where it is.
        Some(rel.unwrap_or(tr!("Empty Pane"))),
        active,
        Message::Editor(EditorMsg::PaneFocused(pane)),
        (
            tr!("Close Pane").to_string(),
            Message::Editor(EditorMsg::ClosePane(pane)),
        ),
        tooltip::Position::Bottom,
    );
    // Where its words do not say the whole of where the file is, the
    // pointer does.
    let tab = match rel {
        Some(rel) if !whole => super::toolbar::tip_at(
            tab,
            crate::highlight::in_order(rel).into_owned(),
            None,
            tooltip::Position::Bottom,
        ),
        _ => tab,
    };
    mouse_area(column![
        hairline(),
        container(tab)
            .width(Fill)
            .padding(Padding {
                top: PANE_TAB_PAD_Y,
                right: PANE_TAB_INSET,
                bottom: PANE_TAB_PAD_Y,
                left: PANE_TAB_INSET,
            })
            .clip(true)
            .style(theme::pane_strip),
        hairline(),
    ])
    .on_press(Message::Editor(EditorMsg::PaneFocused(pane)))
    .into()
}

/// The line between the two panes of a split, from the top of their tabs
/// to the foot of their code.
pub(crate) fn pane_divider() -> Element<'static, Message> {
    container(space().width(1).height(Fill))
        .width(1)
        .height(Fill)
        .style(|_: &iced::Theme| iced::widget::container::Style {
            background: Some(theme::hairline().into()),
            ..Default::default()
        })
        .into()
}

pub(crate) fn welcome(app: &App) -> Element<'_, Message> {
    // On a live remote the hero invites browsing that host, under a line
    // saying which host and whether it was reached; otherwise it offers
    // opening local code or connecting out over SSH, under what Clew is
    // for, in a line.
    let (subtitle, primary, secondary): (String, (&str, Message), (&str, Message)) =
        if app.connection.is_remote() {
            let host = app.connection.label();
            // Said as it is: a host that could not be reached read
            // "Connected to …", with Browse folders offering its folders.
            let (subtitle, primary) = if app.server.ready {
                (
                    tr!("Connected to {host}", host = host),
                    tr!("Browse Folders…"),
                )
            } else if app.handshake_failure.is_some() {
                (
                    tr!("Could not connect to {host}", host = host),
                    tr!("Open Remote…"),
                )
            } else {
                (
                    tr!("Connecting to {host}…", host = host),
                    tr!("Open Remote…"),
                )
            };
            (
                subtitle,
                (primary, Message::Connect(ConnectMsg::Open)),
                (tr!("Disconnect"), Message::Connect(ConnectMsg::Disconnect)),
            )
        } else {
            (
                tr!("Read any codebase easily and smoothly").into(),
                (
                    tr!("Open Folder…"),
                    Message::Project(ProjectMsg::OpenFolderPressed),
                ),
                (tr!("Open Remote…"), Message::Connect(ConnectMsg::Open)),
            )
        };

    let actions = row![
        button(text(primary.0.to_string()).size(ts::EMPHASIS))
            .style(theme::primary_button)
            .padding([8, 20])
            .on_press(super::heard::said(primary.0, primary.1)),
        button(text(secondary.0.to_string()).size(ts::EMPHASIS))
            .style(theme::secondary_button)
            .padding([8, 20])
            .on_press(super::heard::said(secondary.0, secondary.1)),
    ]
    .spacing(10);

    // Brand lockup: the "C" mark on the left, the name on the right — same mark
    // as the app icon (minus the square), so the welcome reads as part of the app.
    // Tint the mark to a soft foreground tone so it reads on every theme — the
    // asset's own light-grey stroke washes out on light backgrounds.
    let mark = iced::widget::svg(iced::widget::svg::Handle::from_memory(MARK_SVG))
        .width(Length::Fixed(52.0))
        .height(Length::Fixed(52.0))
        .style(|_theme, _status| iced::widget::svg::Style {
            color: Some(theme::fg_muted()),
        });
    let brand = row![mark, text("Clew").size(ts::HERO).color(theme::fg_bright())]
        .spacing(14)
        .align_y(iced::Center);

    let mut page = column![
        brand,
        space().height(4),
        text(subtitle).size(ts::BASE).color(theme::fg_muted()),
        space().height(22),
        actions,
    ]
    .spacing(6)
    .align_x(iced::Center);
    // The folders opened here before, to open again in a click: every
    // return to a project went through the folder dialog.
    if !app.connection.is_remote() && !app.recent_folders.is_empty() {
        let rows = app.recent_folders.iter().map(|folder| {
            let (name, place) = crate::app::recent::said(folder);
            // Where it is, cut from the middle: its end tells two folders
            // apart, and cut at the end ("/tmp/claude-0/-home-user-Cl") it
            // was the part lost.
            let name_w = super::steady::width_of(&name, ts::BODY, crate::fonts::UI);
            let room = (RECENT_W - RECENT_ROW_AROUND - name_w).max(0.0);
            let place = super::steady::cut_middle(&place, room, ts::SMALL);
            let row = row![
                glyph::icon(Glyph::Folder, theme::fg_muted(), 14.0),
                text(name.clone())
                    .size(ts::BODY)
                    .color(theme::accent())
                    .wrapping(Wrapping::None),
                text(place)
                    .size(ts::SMALL)
                    .color(theme::dim())
                    .wrapping(Wrapping::None),
            ]
            .spacing(8)
            .align_y(iced::Center);
            let open = button(container(row).width(Fill).clip(true))
                .style(theme::list_row(false))
                .width(Fill)
                .padding([4, 8])
                .on_press(super::heard::said_to(
                    tr!("Open"),
                    &name,
                    Message::Project(ProjectMsg::FolderPicked(Some(folder.clone()))),
                ));
            let open = super::toolbar::tip_at(
                open,
                folder.display().to_string(),
                None,
                tooltip::Position::Bottom,
            );
            // Taken off the list: a folder moved or no longer wanted stayed
            // on it for good. Said with the folder it takes off.
            let forget = super::heard::about(&name, || {
                super::chrome::remove_button(
                    tr!("Remove from Recent"),
                    Message::Project(ProjectMsg::ForgetRecent(folder.clone())),
                )
            });
            row![open, forget].spacing(2).align_y(iced::Center).into()
        });
        page = page.push(space().height(18)).push(
            column![
                // Headed as every panel's sections are, in from the edge
                // as far as its rows' words.
                container(super::explain_view::section_label(tr!("Recent")))
                    .padding(iced::padding::left(8)),
                Column::with_children(rows).spacing(2),
            ]
            .spacing(6)
            .width(Length::Fixed(RECENT_W)),
        );
    }
    center(page).into()
}

/// The width of the welcome screen's recent folders.
const RECENT_W: f32 = 360.0;

/// What a recent folder's row takes beside its name and place: the row's
/// padding, the folder icon, the gaps, and the × after it.
const RECENT_ROW_AROUND: f32 =
    2.0 * 8.0 + 14.0 + 2.0 * 8.0 + 2.0 + super::chrome::REMOVE_SIDE + 4.0;

/// The Clew "C" mark (monochrome arcs, transparent background) for the welcome
/// screen. Rendered with a theme-adaptive tint (see `welcome`), so the asset's
/// own stroke colour doesn't matter.
const MARK_SVG: &[u8] = include_bytes!("../../assets/icon/mark.svg");

/// Render a markdown file (`doc`) as a document — readmes, changelogs —
/// as GitHub shows it ([`super::document`]), instead of raw source. Links
/// open via the normal `OpenLink` path; the mouse area keeps click-to-focus
/// working like the code view (`PageBeside`, which also lets go of the wash
/// on what a jump landed on), and the reader's scroll counts as it does
/// there (`reader_scroll_report`).
pub(crate) fn markdown_pane<'a>(
    app: &'a App,
    pane: usize,
    v: &'a Viewer,
    doc: &'a crate::editor::mddoc::Doc,
) -> Element<'a, Message> {
    let read_in = super::spots::InPane {
        pane,
        seen: &v.page.seen,
        gone_to: v.target_line.and(v.page.gone_to),
        flipped: Some(&v.page.flipped),
    };
    let page = super::document::document_in(app, doc, Some(read_in));
    // A file of formulas just opened: held back the moment they take to
    // typeset, so the page is not drawn with gaps and then again with
    // its formulas. One read again with a formula more is drawn as it is.
    let page = if app.formulas.mostly_coming(doc) {
        super::late::late(&v.abs, page)
    } else {
        page
    };
    // Scrolled by the reader, it goes nowhere by itself any more, and is read
    // where it is scrolled to.
    let goes = v.page.goal.is_some() || v.page.turned.is_some() || v.page.at_caret;
    let report = reader_scroll_report(app, pane, &v.abs)
        .or_else(|| goes.then_some(Message::Editor(EditorMsg::ReaderScrolled(pane))));
    mouse_area(reader_scroll_asked(
        scrollable(page)
            .id(doc_scroll_id(pane))
            .width(Fill)
            .height(Fill)
            .direction(thin_scroll())
            .style(theme::overlay_scrollbar),
        report,
        super::outline::asks_where(app, pane),
    ))
    .on_press(Message::Editor(EditorMsg::PageBeside(pane)))
    .into()
}

pub(crate) fn code_pane<'a>(app: &'a App, pane: usize, v: &'a Viewer) -> Element<'a, Message> {
    // The lines of this file the reader has a note at, for the gutter's
    // ribbon.
    let marked = app.noted_lines(v);

    // Debug: this file's breakpoints (and which are conditional), plus the
    // current stopped line (if here).
    let file_bps = app.debug.breakpoints.get(&v.abs);
    let breakpoints: std::collections::HashSet<usize> = file_bps
        .map(|m| m.keys().copied().collect())
        .unwrap_or_default();
    let cond_breakpoints: std::collections::HashSet<usize> = file_bps
        .map(|m| {
            m.iter()
                .filter(|(_, bp)| bp.condition.is_some())
                .map(|(l, _)| *l)
                .collect()
        })
        .unwrap_or_default();
    // Only an explicit refusal, never `None`: a breakpoint the adapter has not
    // answered about (no session yet, reply in flight) is not known to be dead.
    let unverified_breakpoints: std::collections::HashSet<usize> = file_bps
        .map(|m| {
            m.iter()
                .filter(|(_, bp)| bp.verified == Some(false))
                .map(|(l, _)| *l)
                .collect()
        })
        .unwrap_or_default();
    // The line of the run whose tab is shown: another tab's run is not
    // the one being read.
    let debug_current = app
        .debug
        .session
        .as_ref()
        .filter(|_| app.real_run_shown())
        .and_then(|d| d.current.as_ref())
        .filter(|(p, _)| *p == v.abs)
        .map(|(_, line)| *line);
    // A fake debug session's line, in the accent: what was reasoned, not
    // where a program stopped.
    let fake_current = app.fake_line(&v.abs).or_else(|| app.proof_line(&v.abs));

    let frame = app.window_frame;
    // The block cursor shows only on the active pane while the code view has
    // keyboard focus.
    let cursor = if pane == app.proj.active && app.code_focused {
        v.caret
    } else {
        None
    };

    let mut code = CodeView::new(
        &v.lines,
        v.max_cols,
        app.font_size,
        app.line_height(),
        theme::code_fg(),
        move |(line, col)| Message::Editor(EditorMsg::SelectStart { pane, line, col }),
        move |(line, col)| Message::Editor(EditorMsg::SelectDrag { pane, line, col }),
        // The pointer is in the window's coordinates; what is placed at it
        // is inside the window's frame.
        move |(line, col), at| {
            Message::Hover(HoverMsg::ContextMenuOpened {
                pane,
                line,
                col,
                x: at.x - frame,
                y: at.y - frame,
            })
        },
    )
    .generation(v.generation())
    .lines_generation(v.lines_generation())
    .selection(v.selection_ordered())
    .cursor(cursor)
    .jump_labels(app.code_jump_labels(pane, v))
    .reading_line(match pane == app.proj.active {
        true => v.caret.map(|(line, _)| line),
        false => app.word_beside(pane).map(|(line, _)| line),
    })
    .highlights(app.code_highlights(pane, v))
    .sticky(app.sticky_headers(v))
    .bookmarks(marked)
    .breakpoints(breakpoints)
    .cond_breakpoints(cond_breakpoints)
    .unverified_breakpoints(unverified_breakpoints)
    .debug_current(debug_current.or(fake_current))
    .debug_simulated(debug_current.is_none() && fake_current.is_some())
    .inlay_hints(v.inlay_hints(), theme::dim())
    .inactive(v.inactive_lines())
    // The line that says why the lines under it are left out, with the
    // reason beside it.
    .inactive_heads(v.inactive_heads(), move |pred| {
        use crate::inactive::CfgReason;
        Some(
            match crate::inactive::rust_cfg_reason(
                pred,
                &app.proj.reading_target,
                &app.proj.build_facts,
                Some(&v.rel),
            )? {
                CfgReason::Target(target) => {
                    tr!(
                        "not built for {target}",
                        target = super::statusbar::target_name(&target)
                    )
                }
                CfgReason::Features => tr!("not built with these features").to_string(),
            },
        )
    })
    // The summary of those two and the folds, kept current by the viewer's
    // setters — else the view re-derives it, hashing every chip, per build.
    .annotations(v.annotations())
    .folds(v.visible_rows(), &v.fold_header_set, &v.collapsed)
    .on_drag_scroll(move |by| Message::Editor(EditorMsg::DragScrolled { pane, by }))
    .on_fold(move |line| Message::Editor(EditorMsg::FoldToggle { pane, line }))
    // (Only where a debugger would stop at one.)
    .on_breakpoint(has_debugger(v.lang_key).then_some(move |line| {
        Message::Debug(DebugMsg::BreakpointToggle {
            path: v.abs.clone(),
            line,
        })
    }))
    // A ▶ on each line something runs from: a click offers Run and Debug.
    .run_marks(app.run_marks(v), move |line, at| {
        Message::Hover(HoverMsg::RunMarkClicked {
            pane,
            line,
            x: at.x - frame,
            y: at.y - frame,
        })
    })
    .indent_guides(app.show_indent_guides)
    .git_gutter(v.git.as_deref())
    .blame(
        if pane == app.proj.active && app.code_focused && app.show_inline_blame {
            app.blame_annotation(v)
        } else {
            None
        },
    )
    .on_hover(move |(line, col), at| {
        Message::Hover(HoverMsg::Requested {
            pane,
            line,
            col,
            x: at.x - frame,
            y: at.y - frame,
        })
    })
    .on_hover_end(|| Message::Hover(HoverMsg::Cleared))
    .on_gutter(move |line, at| {
        Message::Hover(HoverMsg::Gutter {
            pane,
            line,
            x: at.x - frame,
            y: at.y - frame,
        })
    });
    // The minimap is opt-in (toggle in the "More" menu); without the callback
    // the widget draws no minimap band at all.
    if app.show_minimap {
        code = code.on_minimap(move |fraction| {
            Message::Editor(EditorMsg::MinimapScrolled { pane, fraction })
        });
    }
    // Find matches are painted from the find state itself (sorted, borrowed),
    // not copied into the highlight list per view — see `code_highlights`.
    if pane == app.proj.active && app.proj.find.open {
        code = code.find_matches(&app.proj.find.matches, app.proj.find.current);
    }

    // Scrolling runs on past the last line until it is the first in view, so
    // a file's end reads as any other part of it: under the line read, with
    // room after it, as the design shows the end of `lib.rs`.
    let overscroll = (v.viewport_h - app.line_height()).max(0.0);
    let scroller = reader_scroll(
        scrollable(column![code, space().height(overscroll)])
            .id(code_scroll_id(pane))
            .on_scroll(move |viewport| Message::Editor(EditorMsg::Scrolled(pane, viewport)))
            .direction(both_scroll())
            .style(theme::overlay_scrollbar)
            .width(Fill)
            .height(Fill),
        reader_scroll_report(app, pane, &v.abs),
    );
    // Its height, as it is shown and whenever it changes: the scroll says
    // nothing while the code fits, and a view grown until it did kept the
    // scroll that showed its last lines, over an empty view.
    let measure = move |size: iced::Size| {
        Message::Editor(EditorMsg::ViewMeasured {
            pane,
            height: size.height,
        })
    };
    let scroller = iced::widget::sensor(scroller)
        .on_show(measure)
        .on_resize(measure);

    // The design's breath between the sheet's header and the first line.
    // (A line of the file's summary stood here, cut where its room ended,
    // with a × of its own: the margin says the file's note whole.)
    column![space().height(CODE_TOP_PAD), scroller].into()
}

/// Room above the code's first line.
const CODE_TOP_PAD: f32 = 6.0;

/// What stands over the first line of `pane`'s code, from the top of its
/// pane: its tab, in a split, the find bar, where it is open, and the room
/// above the line.
pub(crate) fn over_the_code(app: &App, pane: usize) -> f32 {
    // The tab between its two lines, with its room over and under it.
    let tab = super::chrome::TAB_H + 2.0 * PANE_TAB_PAD_Y + 2.0;
    let tab = if app.proj.split { tab } else { 0.0 };
    let found = app.proj.find.open && pane == app.proj.active;
    let find = FIND_FIELD_H + 2.0 * FIND_BAR_PAD + 2.0 * FIND_BAR_ROOM;
    let find = if found { find } else { 0.0 };
    tab + find + CODE_TOP_PAD
}

// ---------------------------------------------------------------- outline

/// Narrowest window the right panel is drawn in: below it, the reader gets
/// the width.
pub(crate) const RIGHT_PANEL_MIN_WINDOW_W: f32 = 950.0;

/// The least the code keeps beside the margin before the margin gives up
/// its width, and the least the margin keeps.
const CODE_MIN_W: f32 = 560.0;
const MARGIN_MIN_W: f32 = 240.0;

/// The margin's width as laid out: the width chosen, given up — down to
/// [`MARGIN_MIN_W`] — where the code would otherwise have less than
/// [`CODE_MIN_W`]. At 1100 px the margin kept its full width and the code
/// had 445 px: most lines cut, the cut shown only by a scrollbar.
pub(crate) fn margin_w(app: &App) -> f32 {
    let spare = super::sheet::sheet_room(app) - CODE_MIN_W;
    app.right_width.min(spare.max(MARGIN_MIN_W))
}

/// Whether the right panel is drawn: asked for, and room and a file for it.
/// The one test the view and the tutorial's spotlight both use — the
/// spotlight used to take `show_right_panel` alone and framed a panel the
/// view had hidden (a split, a narrow window, no file).
///
/// Not beside a page that covers the panes (the Overview, Stats, Glossary,
/// a Docs page): its notes are of the file under it, and the sheet's
/// header, whose View menu shows and hides it, is not drawn there either.
pub(crate) fn right_panel_shown(app: &App) -> bool {
    app.show_right_panel && right_panel_fits(app)
}

/// Whether the margin has a place to be shown, asked for or not: a file
/// open alone (not split, not covered), in a window wide enough.
pub(crate) fn right_panel_fits(app: &App) -> bool {
    !app.proj.split
        && app.window_width >= RIGHT_PANEL_MIN_WINDOW_W
        && app.active_viewer().is_some()
        && super::docs_stats::pane_cover(app).is_none()
}

/// The reading panel — the margin beside the code: notes on what is read
/// (the note on the function the caret is in, raised as a card, over this
/// file's symbols with theirs), the calls around that function, and its
/// history. Hidden on narrow/split windows or with no file open.
pub(crate) fn right_panel(app: &App) -> Option<Element<'_, Message>> {
    if !right_panel_shown(app) {
        return None;
    }
    let body: Element<'_, Message> = match app.margin_tab_shown() {
        crate::MarginTab::Notes => margin_notes(app),
        crate::MarginTab::Calls => margin_calls(app),
        crate::MarginTab::History => margin_history(app),
        crate::MarginTab::Goals => margin_goals(app),
    };
    Some(
        container(body)
            .width(Length::Fixed(margin_w(app)))
            .height(Fill)
            .style(theme::on_sheet)
            .into(),
    )
}

/// Height given to a note beside the code: its name and up to four lines
/// of what it says. Every note is as tall, so each can be placed level
/// with its function before it is drawn.
const NOTE_H: f32 = 104.0;
/// The least the raised card is given, however short the margin: its head,
/// a line of what it says, and its two rows of facts and actions.
const RAISED_CARD_LEAST: f32 = 134.0;
/// Room kept between notes that would otherwise overlap.
const NOTE_GAP: f32 = 8.0;
/// The least the raised card is given for the explanation in blocks, where
/// the margin has it.
const WALKTHROUGH_NOTE_MIN_H: f32 = 420.0;
/// The least margin the explanation in blocks is given, however short the
/// margin: the 193 pixels a summary's card had.
const WALKTHROUGH_NOTE_LEAST_ROOM: f32 = 193.0;

/// How much narrower the card's words are than the margin: the margin's
/// padding and the card's, on both sides.
const ACTIVE_NOTE_TEXT_INSET: f32 = 44.0;

/// The face a raised note's action is set in: semibold for an accent one.
fn note_action_font(accent: bool) -> iced::Font {
    crate::fonts::in_control(if accent {
        crate::fonts::UI_SEMIBOLD
    } else {
        crate::fonts::UI_MEDIUM
    })
}

/// The room the note's date keeps: as wide as any date, "Uncommitted" or
/// "History" — what it says before the file's history is read, and after.
fn note_history_room() -> f32 {
    super::steady::widest(
        &[tr!("History"), tr!("Uncommitted")],
        NOTE_ACTION_SIZE,
        note_action_font(false),
    )
    .max(widest_short_date(NOTE_ACTION_SIZE, note_action_font(false)))
}

/// The one slot Explain and Try again take turns in.
fn note_explain_room() -> f32 {
    let words = [tr!("Explain"), tr!("Try Again")];
    super::steady::widest(&words, NOTE_ACTION_SIZE, note_action_font(true)).max(
        super::steady::widest(&words, NOTE_ACTION_SIZE, note_action_font(false)),
    )
}

/// How wide a raised note's action is: its icon and the gap after it, its
/// words (in `room` at the least), and its padding.
fn note_action_w(label: &str, accent: bool, room: Option<f32>) -> f32 {
    let own = super::steady::width_of(label, NOTE_ACTION_SIZE, note_action_font(accent));
    13.0 + 6.0 + room.map_or(own, |room| room.max(own)).ceil() + 2.0 * NOTE_ACTION_PAD_X
}

/// Whether a failed card's Settings says its name: where Try again,
/// Settings and Ask's icon fit one row of a card `width` wide. Where they
/// do not, it is its icon alone, its name in its tip — "Ask" fell onto a
/// line of its own, under the two.
fn card_settings_words(width: f32) -> bool {
    // Beside Ask's icon alone: Ask is the one to go to its icon first — it
    // has its pill, and a bare gear read as nothing the status bar and the
    // Ask card call "Settings".
    let room = width - ACTIVE_NOTE_TEXT_INSET + NOTE_ACTION_PAD_X;
    let row = [
        note_action_w("", true, Some(note_explain_room())),
        note_action_w(tr!("Settings"), false, None),
        note_action_w("", true, None),
    ];
    wrapped_lines(&row, room) == 1
}

/// Whether a card's Ask says its name: where it fits on the row with
/// Explain (or Try again) and, for a failure Settings can put right,
/// Settings. Where it does not, it is its icon alone, its name in its tip
/// — in French at 1100 px "Questions" fell onto a line of its own, right
/// over Ask's pill, which says the same.
fn card_ask_words(width: f32, explain_slot: bool, fix: bool) -> bool {
    if !explain_slot {
        return true;
    }
    let room = width - ACTIVE_NOTE_TEXT_INSET + NOTE_ACTION_PAD_X;
    let mut row = vec![note_action_w("", true, Some(note_explain_room()))];
    if fix {
        let settings = if card_settings_words(width) {
            tr!("Settings")
        } else {
            ""
        };
        row.push(note_action_w(settings, false, None));
    }
    row.push(note_action_w(tr!("Ask"), true, None));
    wrapped_lines(&row, room) == 1
}

/// How many lines a row of the card's actions `widths` wide (2 apart)
/// takes where `room` is all there is, as iced wraps it.
fn wrapped_lines(widths: &[f32], room: f32) -> usize {
    let mut lines = 1;
    let mut x = 0.0;
    for &w in widths {
        if x > 0.0 && x + w > room {
            lines += 1;
            x = 0.0;
        }
        x += w + 2.0;
    }
    lines
}

/// Why the Explain of `node` failed, while it has no note, in the language
/// spoken now.
fn explain_failed(app: &App, node: &crate::explain::Node) -> Option<String> {
    if app.proj.explain.cache.contains_key(node) {
        return None;
    }
    app.proj
        .explain
        .node_failed
        .as_ref()
        .filter(|(of, ..)| of == node)
        .map(|(_, why, _)| (why.0)())
}

/// The Language model setting the failed Explain of `node` is about, if
/// one is: where the card's Settings goes.
fn explain_failed_fix(
    app: &App,
    node: &crate::explain::Node,
) -> Option<crate::app::state::LlmField> {
    if app.proj.explain.cache.contains_key(node) {
        return None;
    }
    app.proj
        .explain
        .node_failed
        .as_ref()
        .filter(|(of, ..)| of == node)
        .and_then(|(.., fix)| *fix)
}

/// Height of the raised card while it shows the explanation in blocks: a
/// long read, block by block, given the margin from where the card starts
/// down to `room` (the margin's foot) — and, where its function is low in
/// view, at least [`WALKTHROUGH_NOTE_MIN_H`], the card raised to fit. In a
/// summary's 193 pixels it showed three lines of the first block, the last
/// cut through.
fn walkthrough_note_h(room: f32, top: f32) -> f32 {
    let room = room.max(WALKTHROUGH_NOTE_LEAST_ROOM);
    (room - top.max(0.0)).max(WALKTHROUGH_NOTE_MIN_H).min(room)
}
/// How far the raised card reaches above its function's first line: the
/// design's 9, and the pixel of the edge it draws round itself (outside its
/// box, where iced draws a border inside), so its name is where the
/// design's is.
const ACTIVE_NOTE_LIFT: f32 = 10.0;
/// The raised card's edge: the design draws it as a ring round the card.
const NOTE_EDGE: f32 = 1.0;
/// The room between the margin's sides and its notes as they are seen:
/// the design's 4 and 12. The margin's tabs, over it in the sheet's header,
/// keep the same, so the first tab starts where the notes do and its
/// toggle ends where they end; Ask's card ends there too.
pub(crate) const NOTE_INSET_LEFT: f32 = 4.0;
pub(crate) const NOTE_INSET_RIGHT: f32 = 12.0;

/// The margin's Notes: clew's note on each function and type of the open
/// file, level with it in the code; the note on the one the caret is in
/// raised as a card, with its calls, its history, and a way to ask about
/// it. Between them, the file's own note heads the margin.
fn margin_notes(app: &App) -> Element<'_, Message> {
    use crate::explain::Node;
    let Some(v) = app.active_viewer() else {
        return slot();
    };
    let active = app.proj.explain.view.as_ref();
    let explained = crate::explain::explained_as(&v.abs, &v.symbols);
    let Some(active) = active else {
        // Nothing under the caret, and nothing of this file explained: say
        // how a note comes to be.
        let any_note = v
            .symbols
            .iter()
            .zip(&explained)
            .filter_map(|(sym, explained)| Some(explained.as_ref()?.node(&v.abs, &sym.name)))
            .any(|node| app.proj.explain.cache.contains_key(&node));
        if !any_note {
            return compact_empty_state(Glyph::Explanations, into_a_function(Some(&v.abs)));
        }
        return notes_beside_code(app, v, None, explained);
    };
    // A folder, or another file, ⌘-clicked: its note, whole, at the top.
    let elsewhere = match active {
        Node::Function { file, .. } | Node::Type { file, .. } | Node::File(file) => *file != v.abs,
        Node::Folder(_) => true,
    };
    if elsewhere {
        // As tall as what it says, up to the margin's foot, where what it
        // says scrolls over its actions — as the raised card beside the
        // code is. (It stopped at six tenths of the window, whatever the
        // margin had.)
        use super::note_stack::Place;
        return container(super::note_stack::stack(
            vec![(
                Place::Raised {
                    y: 0.0,
                    height: None,
                    least: RAISED_CARD_LEAST,
                },
                explain_content(app),
            )],
            notes_foot(app),
            NOTE_GAP,
        ))
        .width(Fill)
        .height(Fill)
        .clip(true)
        .padding(Padding {
            top: 0.0,
            right: NOTE_INSET_RIGHT,
            bottom: 0.0,
            left: NOTE_INSET_LEFT - NOTE_EDGE,
        })
        .into();
    }
    // A file with nothing in it: said, where its notes would be. The
    // margin stood blank, as if they were on their way.
    if v.source.trim().is_empty() {
        return compact_empty_state(Glyph::Explanations, tr!("Nothing to Explain"));
    }
    notes_beside_code(app, v, Some(active), explained)
}

/// The notes of [`margin_notes`], each level with what it is on — what each
/// symbol is `explained` as: `active` is what the caret is in, raised as a
/// card.
fn notes_beside_code<'a>(
    app: &'a App,
    v: &'a Viewer,
    active: Option<&'a crate::explain::Node>,
    explained: Vec<Option<crate::explain::As>>,
) -> Element<'a, Message> {
    use crate::explain::Node;
    let build = move |size: iced::Size| {
        let lh = app.line_height();
        // The code runs down to the margin's foot; what is above it in the
        // pane (the find bar) is the difference in height.
        let offset = (size.height - v.viewport_h).max(0.0);
        let y_of =
            |line1: usize| offset + v.row_of(line1.saturating_sub(1)) as f32 * lh - v.scroll_y;
        // The raised note stops above Voice's pill.
        let foot = notes_foot(app);
        // While the diff or Time Travel stands in the code's place, none of
        // its lines is on screen to be level with: the note the caret is in
        // heads the margin — where it is with its function at the top of the
        // code — and no other is laid beside lines that are not there. Each
        // was placed by the hidden code's scroll, under the diff's banner:
        // the raised note a banner lower than without it, the rest beside
        // whatever of the diff was there.
        let replaced = code_replaced(app, v);
        use super::note_stack::Place;
        let mut notes: Vec<(Place, Element<'_, Message>)> = Vec::new();
        // A file with nothing in it has no note to offer: its card offered
        // Explain and Ask of an empty file.
        if matches!(active, Some(Node::File(_))) && !v.source.trim().is_empty() {
            let name = v.rel.rsplit('/').next().unwrap_or(&v.rel).to_string();
            // As tall as what it says, up to the margin's foot, as a
            // function's card is: it was four lines, the fifth cut through
            // its letters, over half a margin left empty.
            notes.push((
                Place::Raised {
                    y: 0.0,
                    height: None,
                    least: RAISED_CARD_LEAST,
                },
                super::fresh::fresh_for(
                    &v.abs,
                    active_note(
                        app,
                        name,
                        tr!("file").into(),
                        NoteOf::File,
                        size.width,
                        None,
                    ),
                ),
            ));
        }
        for (index, (sym, &explained)) in v.symbols.iter().zip(&explained).enumerate() {
            use crate::explain::As;
            let Some(explained) = explained else {
                continue;
            };
            // What the caret is in (in this file, the margin's own).
            let is_active = match (active, explained) {
                (Some(Node::Function { name, ordinal, .. }), As::Function(o))
                | (Some(Node::Type { name, ordinal, .. }), As::Type(o)) => {
                    *name == sym.name && *ordinal == o
                }
                _ => false,
            };
            let y = y_of(sym.line);
            if replaced && !is_active {
                continue;
            }
            // Only what is in view is looked up: the raised card is kept on
            // screen wherever its function is (below).
            if !replaced && !is_active && (y + NOTE_H < 0.0 || y > size.height) {
                continue;
            }
            let node = explained.node(&v.abs, &sym.name);
            let cached = app.proj.explain.cache.get(&node);
            if !is_active && cached.is_none() {
                continue;
            }
            // The caret's card stays on screen as the code scrolls: at the
            // margin's top while its function is above the view, at its foot
            // while below — with the way back to it. It went away with its
            // function, and the reader looking on down lost what they were
            // reading. Away is its line out of sight.
            let away = if !is_active || replaced {
                None
            } else if y < 0.0 {
                Some(true)
            } else if y + lh > size.height - foot {
                Some(false)
            } else {
                None
            };
            let meta = tr!(
                "{kind}, line {line}",
                kind = kind_in_words(v.lang_key, shown_kind(&v.symbols, index)),
                line = sym.line
            );
            if is_active {
                // As tall as what it says and its actions, up to the
                // margin's foot — the explanation in blocks, a long read,
                // given the margin from where the card starts.
                let top = y - ACTIVE_NOTE_LIFT;
                let blocks = app.proj.explain.showing_detail;
                let card = active_note(
                    app,
                    sym.name.clone(),
                    meta,
                    NoteOf::Symbol { sym, explained },
                    size.width,
                    away.map(|up| (up, sym.line)),
                );
                notes.push((
                    Place::Raised {
                        y: if replaced { 0.0 } else { top },
                        height: blocks.then(|| walkthrough_note_h(size.height - foot, top)),
                        least: RAISED_CARD_LEAST,
                    },
                    // Another function's card starts afresh: what one said,
                    // scrolled, was the next one's scroll.
                    super::fresh::fresh_for(&(&sym.name, explained, blocks), card),
                ));
            } else {
                let summary = cached
                    .map(|c| crate::app::shown_summary(c).into_owned())
                    .unwrap_or_default();
                notes.push((
                    Place::Plain {
                        y: y.max(0.0),
                        height: NOTE_H,
                    },
                    container(plain_note(
                        sym.name.clone(),
                        named_in_code(&v.abs, &sym.kind),
                        meta,
                        summary,
                        sym.line,
                        size.width,
                    ))
                    .height(Length::Fixed(NOTE_H))
                    .width(Fill)
                    .clip(true)
                    .into(),
                ));
            }
        }
        // The design's 4 and 12 to a note's box: at the left, 4 from the
        // margin's edge, the divider's line its first point; at the right,
        // 12 from the sheet's — the line the margin's toggle over it and
        // Ask's card under it end on too (it stood at 11, a point past
        // both).
        container(super::note_stack::stack(notes, foot, NOTE_GAP))
            .width(Fill)
            .height(Fill)
            .clip(true)
            .padding(Padding {
                top: 0.0,
                right: NOTE_INSET_RIGHT,
                bottom: 0.0,
                left: NOTE_INSET_LEFT - NOTE_EDGE,
            })
            .into()
    };
    // Built only when laid out, which a gathering of what voice can press
    // never does: built once more for it, here, so a note's buttons are
    // said as clicked.
    if super::heard::gathering() {
        drop(build(iced::Size::new(
            MARGIN_GATHER_W,
            v.viewport_h.max(1.0),
        )));
    }
    iced::widget::responsive(build).into()
}

/// The width the margin's notes are built at when only gathered.
const MARGIN_GATHER_W: f32 = 320.0;

/// Whether the active pane shows something else in `v`'s code's place —
/// its diff, Time Travel, what it holds as data, or its page — as
/// [`pane_view`] decides.
fn code_replaced(app: &App, v: &Viewer) -> bool {
    time_travel_on_screen(app).is_some()
        || app.proj.diff.as_ref().is_some_and(|d| d.abs == v.abs)
        || v.shows_data().is_some()
        || v.shows_page().is_some()
        || v.awaits_page()
}

/// A note's head: the name it is about (as code, for a function) and what
/// kind of thing that is, where — whole, the name cut short with an
/// ellipsis to leave it room in `room` (the note's inside width): "function,
/// line 87" ran under the margin's edge behind a long name. `back`, while
/// the note stands away from its function (the caret's card, kept on screen
/// as the code scrolls), makes "line 59" the way back there, its arrow
/// pointing where the function is.
fn note_head<'a>(
    name: String,
    meta: String,
    code: bool,
    raised: bool,
    room: f32,
    back: Option<(bool, usize)>,
) -> Element<'a, Message> {
    let name_font = note_name_font(code);
    let meta_w = super::steady::width_of(&meta, ts::SMALL, crate::fonts::UI)
        + if back.is_some() {
            BACK_ICON + 4.0 + 2.0 * BACK_PAD_X
        } else {
            0.0
        };
    let shown = super::steady::cut(
        &name,
        (room - meta_w - HEAD_GAP).max(0.0),
        NOTE_NAME_SIZE,
        name_font,
    );
    let meta_text = text(meta)
        .size(ts::SMALL)
        .line_height(ts::normal_line(ts::SMALL))
        .color(theme::dim())
        .wrapping(Wrapping::None);
    let meta: Element<'a, Message> = match back {
        Some((up, line)) => {
            let said = tr!("Go to Line {n}", n = line);
            super::toolbar::tip_at(
                button(
                    row![
                        glyph::icon(
                            if up {
                                Glyph::ChevronUp
                            } else {
                                Glyph::ChevronDown
                            },
                            theme::dim(),
                            BACK_ICON,
                        ),
                        meta_text,
                    ]
                    .spacing(4)
                    .align_y(iced::Center),
                )
                .style(theme::icon_button(false))
                .padding([0.0, BACK_PAD_X])
                .on_press(super::heard::said(
                    &said,
                    Message::Editor(EditorMsg::OutlineJump(line)),
                )),
                said,
                None,
                tooltip::Position::Top,
            )
        }
        None => meta_text.into(),
    };
    // Each in its face's own line height, as the design sets the head: the
    // row as tall as the taller, the two on one baseline. (The name is cut
    // to leave the gap: one of the row's own on either side of the filler
    // was two, and pushed the words at the right past the note's padding.)
    row![note_name(shown, code, raised), space().width(Fill), meta,]
        .align_y(iced::Center)
        .into()
}

/// The least room between a note's name and what it is, at the right.
const HEAD_GAP: f32 = 8.0;

/// The name a note is about, as every note's head sets it — the margin's
/// notes, the raised card and a ⌘-clicked file's or folder's card alike: a
/// function's as code, at [`NOTE_NAME_SIZE`], semibold, in its face's own
/// line height; muted on a note not raised. The ⌘-clicked card set it a
/// size up, bold and brighter, beside a raised card setting it so.
pub(crate) fn note_name<'a>(shown: String, code: bool, raised: bool) -> iced::widget::Text<'a> {
    text(shown)
        .size(NOTE_NAME_SIZE)
        .line_height(if code {
            ts::normal_line_code(NOTE_NAME_SIZE)
        } else {
            ts::normal_line(NOTE_NAME_SIZE)
        })
        .font(note_name_font(code))
        .color(if raised {
            theme::fg()
        } else {
            theme::fg_muted()
        })
        .wrapping(Wrapping::None)
}

/// Whether a symbol of `kind` in `file` is called by a name of the code: not
/// a document's section or statement, whose name is its heading's words.
pub(crate) fn named_in_code(file: &std::path::Path, kind: &str) -> bool {
    use clew_core::passages;
    match kind {
        passages::kind::WORK => true,
        // (Lean's are declared by a name.)
        passages::kind::THEOREM => !crate::highlight::is_document(file),
        kind => !passages::is_passage(kind),
    }
}

/// The face a note's name is set in: a function's as code.
fn note_name_font(code: bool) -> iced::Font {
    if code {
        crate::fonts::CODE_SEMIBOLD
    } else {
        crate::fonts::UI_SEMIBOLD
    }
}

/// The way back's arrow, and the room either side of it and its words.
const BACK_ICON: f32 = 11.0;
const BACK_PAD_X: f32 = 4.0;

/// A note's inside width in a margin `width` wide: the margin's own room
/// either side, and the note's (14 and its edge each side). A pixel over
/// what it is drawn in, a note's last line was measured to hold a word it
/// had no room for, which went on to a line of its own.
fn note_room(width: f32) -> f32 {
    let margin = NOTE_INSET_LEFT - NOTE_EDGE + NOTE_INSET_RIGHT;
    (width - margin - 2.0 * (14.0 + NOTE_EDGE)).max(0.0)
}

/// How many lines of its summary a plain note has under its head, in its
/// [`NOTE_H`].
const PLAIN_NOTE_LINES: usize = 3;

/// A note's name, over what is said of it: the panels' body text.
const NOTE_NAME_SIZE: f32 = ts::BODY;

/// A note on a function the caret is not in: what clew says of it, a
/// click away from the function itself.
fn plain_note<'a>(
    name: String,
    code: bool,
    meta: String,
    summary: String,
    line: usize,
    width: f32,
) -> Element<'a, Message> {
    let room = note_room(width);
    // As many whole lines as the note has under its head, the last ending
    // in an ellipsis where there is more: clipped at the note's foot, it
    // stopped mid-sentence, the line under it sliced through.
    let summary = super::steady::cut_lines(
        &summary,
        room,
        PLAIN_NOTE_LINES,
        super::explain_view::NOTE_SIZE,
        super::explain_view::NOTE_LINE_HEIGHT,
        crate::fonts::UI,
    );
    button(
        column![
            note_head(name.clone(), meta, code, false, room, None),
            text(summary)
                .size(super::explain_view::NOTE_SIZE)
                .line_height(super::explain_view::NOTE_LINE_HEIGHT)
                .color(theme::fg_muted()),
        ]
        .spacing(6),
    )
    .style(theme::menu_row)
    .width(Fill)
    .height(Fill)
    .padding([3.0, 14.0 + NOTE_EDGE])
    .on_press(super::heard::row(
        || name.clone(),
        Message::Editor(EditorMsg::OutlineJump(line)),
    ))
    .into()
}

/// The note on what the caret is in, raised as a card: what clew says of
/// it (as it streams in), and what to do next — its calls, its history,
/// a question about it, and, for a function, the explanation block by
/// block, or written afresh.
/// What a raised note is about: a function or type of the open file, or the
/// file.
#[derive(Clone, Copy)]
enum NoteOf<'a> {
    Symbol {
        sym: &'a crate::outline::Symbol,
        explained: crate::explain::As,
    },
    File,
}

/// How the note on a function counts what leans on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Leaning {
    /// The functions the graph has calling it, and the call sites naming
    /// it in them (and at the top of its own file, in no function).
    References { callers: usize, sites: usize },
    /// The functions that call it, when their call sites are not known
    /// here (a remote project's graph comes without them).
    Callers(usize),
    /// The passages of a document that refer to it.
    Places(usize),
}

impl Leaning {
    /// What the note says: "2 callers", the unit the Calls tab, the call
    /// graph and Call hierarchy count in — and the calls too when there are
    /// more of them than callers ("2 callers, 3 calls": one caller calls it
    /// twice), so the reader counting the Calls tab's rows finds the same
    /// number. Not "references": the editor's word for every use of a
    /// name, both ways, where this counts only the calls to it.
    pub(crate) fn label(self) -> String {
        let callers = |n: usize| match n {
            0 => tr!("No callers").to_string(),
            n => trn!("1 caller", "{n} callers", n),
        };
        match self {
            Leaning::References { callers: 0, sites } if sites > 0 => {
                trn!("Called once", "Called {n} times", sites)
            }
            Leaning::References { callers: n, sites } if sites > n => tr!(
                "{callers}, {calls}",
                callers = callers(n),
                calls = trn!("1 call", "{n} calls", sites)
            )
            .to_string(),
            Leaning::References { callers: n, .. } | Leaning::Callers(n) => callers(n),
            Leaning::Places(0) => tr!("No uses").to_string(),
            Leaning::Places(n) => trn!("1 use", "{n} uses", n),
        }
    }
}

/// How much of the project leans on the function `name` (the `ordinal`th
/// of that name in `file`): the call sites naming it in each function the
/// graph has calling it, or, where those functions' call sites are not
/// known, how many such functions there are.
pub(crate) fn leaning_on(
    app: &App,
    file: &std::path::Path,
    name: &str,
    ordinal: u32,
) -> Option<Leaning> {
    let g = &app.proj.project_calls.graph;
    let id = g.id_of_key(file, name, ordinal)?;
    let callers = g.callers_of(id);
    // Counted as the Calls tab lists them: each caller once.
    let caller_count = callers.len();
    if crate::highlight::is_document(file) {
        return Some(Leaning::Places(caller_count));
    }
    // Their call sites, by the caller's file and name: call sites say which
    // function they are in by its name alone, so two callers of one name in
    // one file would count each other's calls.
    let callers: std::collections::BTreeSet<(&std::path::Path, &str)> = callers
        .iter()
        .map(|&c| {
            let node = g.node(c);
            (node.file.as_path(), node.name.as_str())
        })
        .collect();
    let mut sites = 0;
    for (caller_file, caller) in &callers {
        let Some(calls) = app.proj.calls_by_file.get(*caller_file) else {
            return Some(Leaning::Callers(caller_count));
        };
        sites += calls
            .calls
            .iter()
            .filter(|s| s.callee == name && s.caller.as_deref() == Some(*caller))
            .count();
    }
    // The calls at the top of its own file, in no function: Python's
    // `if __name__ == "__main__": main()`, a script's own steps. They are
    // not in the graph, which links functions, and a `main` so called read
    // "0 references". Only a plain function's: a bare call is no method's.
    if g.node(id).kind == "function"
        && let Some(calls) = app.proj.calls_by_file.get(file)
    {
        sites += calls
            .calls
            .iter()
            .filter(|s| s.callee == name && s.caller.is_none() && !s.method)
            .count();
    }
    Some(Leaning::References {
        callers: caller_count,
        sites,
    })
}

/// When lines `first..=last` (1-based) of the open file were last
/// committed, as its blame has it: the newest of their commits — or `None`
/// with no blame, and "Uncommitted" (`Some(None)`) when none of them is
/// committed yet. Lines edited since do not hide the commits the rest have:
/// a file with history and a local change read "Uncommitted", as if new.
fn last_changed(v: &Viewer, first: usize, last: usize) -> Option<Option<i64>> {
    let git = v.git.as_ref()?;
    let lines = git
        .blame
        .get(first.saturating_sub(1)..last.min(git.blame.len()))?;
    if lines.is_empty() {
        return None;
    }
    Some(
        lines
            .iter()
            .filter(|b| !b.uncommitted)
            .map(|b| b.time)
            .max(),
    )
}

/// A commit's day, as a reader says it: "Nov 4", with its year when that
/// is not this one ("Nov 4, 2024"). In UTC.
pub(crate) fn short_date(time: i64, now: i64) -> String {
    // Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
    fn civil(t: i64) -> (i64, u32, u32) {
        let z = t.div_euclid(86_400) + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
        let y = yoe + era * 400 + i64::from(m <= 2);
        (y, m, d)
    }
    // On the reader's calendar, not UTC's.
    let local = crate::app::usage::local_secs;
    let (y, m, d) = civil(local(time));
    let month = crate::i18n::lookup(SHORT_MONTHS[(m - 1) as usize]);
    let date = if y == civil(local(now)).0 {
        tr!("{month} {day}", month = month, day = d)
    } else {
        tr!("{month} {day}, {year}", month = month, day = d, year = y)
    };
    // One date, one piece: wherever it is said, a line never breaks inside
    // it ("checked on Nov / 21.").
    date.replace(' ', "\u{a0}")
}

/// A month by its short name, in the reader's language: "Nov".
pub(super) fn short_month(month: u32) -> String {
    let month = SHORT_MONTHS[(month.clamp(1, 12) - 1) as usize];
    crate::i18n::lookup(month).to_string()
}

/// A day of it: "Nov 21".
pub(super) fn month_and_day(month: u32, day: u32) -> String {
    tr!("{month} {day}", month = short_month(month), day = day)
}

/// The widest [`short_date`] can read, in the reader's language: a slot
/// for one stays as wide as any.
fn widest_short_date(size: f32, font: iced::Font) -> f32 {
    let day = super::steady::widest_figure("28");
    let year = super::steady::widest_figure("2000");
    SHORT_MONTHS
        .iter()
        .map(|m| {
            let date = tr!(
                "{month} {day}, {year}",
                month = crate::i18n::lookup(m),
                day = day,
                year = year
            );
            super::steady::width_of(&date, size, font)
        })
        .fold(0.0, f32::max)
}

/// The months' short names, in the reader's language where shown.
const SHORT_MONTHS: [&str; 12] = [
    tr_noop!("Jan"),
    tr_noop!("Feb"),
    tr_noop!("Mar"),
    tr_noop!("Apr"),
    tr_noop!("May"),
    tr_noop!("Jun"),
    tr_noop!("Jul"),
    tr_noop!("Aug"),
    tr_noop!("Sep"),
    tr_noop!("Oct"),
    tr_noop!("Nov"),
    tr_noop!("Dec"),
];

fn active_note<'a>(
    app: &'a App,
    name: String,
    meta: String,
    of: NoteOf<'a>,
    width: f32,
    back: Option<(bool, usize)>,
) -> Element<'a, Message> {
    use crate::explain::As;
    let code = matches!(of, NoteOf::Symbol { sym, .. }
        if app.active_viewer().is_some_and(|v| named_in_code(&v.abs, &sym.kind)));
    // The file's history on its way (its blame being read): the History
    // action is held back until its date comes. "History" turned into the
    // date a moment later, at every file opened.
    let date_coming = app
        .active_viewer()
        .is_some_and(|v| v.git.is_none() && app.proj.git_latest.contains_key(&v.abs));
    let action = note_action;
    // How much of the project leans on it, and when it last changed — each
    // a way into the margin's tab that says more.
    let v = app.active_viewer();
    let (leaning, changed) = match (of, v) {
        (NoteOf::Symbol { sym, explained }, Some(v)) => (
            match explained {
                As::Function(ordinal) => leaning_on(app, &v.abs, &sym.name, ordinal),
                As::Type(_) => None,
            },
            last_changed(v, sym.line, sym.end_line),
        ),
        (NoteOf::File, Some(v)) => (None, last_changed(v, 1, usize::MAX)),
        _ => (None, None),
    };
    let calls_label = leaning.map_or_else(|| tr!("Calls").to_string(), Leaning::label);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let history_label = match changed {
        Some(Some(time)) => short_date(time, now),
        Some(None) => tr!("Uncommitted").to_string(),
        None => tr!("History").to_string(),
    };
    // As wide as any date, "Uncommitted" or "History" — what it says before
    // the file's history is read, and after.
    let history_room = note_history_room();
    // Not explained: what explains it, first, where the note says so.
    let node = match (of, v) {
        (NoteOf::Symbol { sym, explained }, Some(v)) => Some(explained.node(&v.abs, &sym.name)),
        (NoteOf::File, Some(v)) => Some(crate::explain::Node::File(v.abs.clone())),
        _ => None,
    };
    let unexplained = node
        .as_ref()
        .is_some_and(|n| !app.proj.explain.cache.contains_key(n));
    // Being explained on its own: said where Explain was pressed, which
    // went away and left the card saying "Not explained." as before.
    let explaining = app.proj.explain.running
        && node.is_some()
        && app.proj.explain.pass_target.as_ref() == node.as_ref();
    // Its own Explain failed: why, on the card, and a way to try again.
    let failed = node.as_ref().and_then(|n| explain_failed(app, n));
    let fix = node.as_ref().and_then(|n| explain_failed_fix(app, n));
    // One layout for every card, a function's or a file's: what is known
    // of it on one row — when it last changed, and for a function who calls
    // it — and what to do with it on the row under that: Explain while it
    // is not explained, and Ask. They wrapped as the words fell: a
    // function's Explain alone, its callers alone, its date with Ask; a
    // file's Explain with its date, Ask alone.
    let mut facts = row![].spacing(2).align_y(iced::Center);
    let mut actions = row![].spacing(2).align_y(iced::Center);
    // This function or file, in one call — the card offered only the whole
    // project's Explain All, about 45 calls asked of a reader who wanted
    // one note.
    // Explain and Try again take turns in one slot as wide as the wider;
    // pressed, Explain stays, fainter, its sparkle turning. It became the
    // wider "Explaining…", and "2 callers" went to a row of its own, under
    // the pointer, its tip over the very word the reader waited for.
    let explain_room = note_explain_room();
    // Whether Explain or Try again has its slot on the row.
    let explain_slot = unexplained || explaining;
    // Not to be pressed now: explanations are written one at a time, and
    // a file in no language Clew reads has nothing to explain. It stays,
    // faded: while Explain All ran, or another note was written, it went
    // away and came back, the card a row shorter meanwhile — and on a
    // README it was live, pressed to be told there was no code. Faded
    // says it: no hint over it says why.
    let cannot = !explaining
        && unexplained
        && (app.proj.explain.running
            || (matches!(of, NoteOf::File)
                && v.is_some_and(|v| crate::highlight::detect(&v.abs).is_none())));
    if explaining {
        actions = actions.push(note_explain(
            tr!("Explain"),
            Explains::Busy,
            Some(explain_room),
        ));
    } else if cannot {
        actions = actions.push(note_explain(
            tr!("Explain"),
            Explains::Not,
            Some(explain_room),
        ));
    } else if unexplained && let Some(node) = node {
        // Marked as what spends an AI call is: the sparkle, and a tip.
        // (Never explained: not "Explain this again".)
        let label = if failed.is_some() {
            tr!("Try Again")
        } else {
            tr!("Explain")
        };
        actions = actions.push(note_explain(
            label,
            Explains::Now(
                Box::new(Message::Explain(ExplainMsg::Explain(node))),
                Some(tr!("Explain This with AI (One AI Call)")),
            ),
            Some(explain_room),
        ));
        // A failure Settings can put right — no answer at the address, a
        // key or model refused — and the way there, beside Try again: on
        // a narrow card the reason's "check the base URL in Settings" was
        // cut short, and nothing led there.
        if let Some(field) = fix {
            let words = card_settings_words(width);
            let settings = action(
                Glyph::Settings,
                tr!("Settings").into(),
                false,
                None,
                words,
                Message::Settings(crate::SettingsMsg::Fix(field)),
            );
            actions = actions.push(if words {
                Element::from(settings)
            } else {
                chrome_tip(settings, tr!("Settings"), None)
            });
        }
    }
    // A count and a date read as facts, not controls: each is named, where
    // the pointer rests, by the margin's tab it leads to — as the tab's own
    // icon is. ("When it last changed. Click for this file's commits" was
    // two sentences of what the date and a press already say.)
    let tipped = |control, tip: &str| {
        super::toolbar::tip_at(control, tip.to_string(), None, tooltip::Position::Top)
    };
    // The date first, in a room as wide as any: the count after it may
    // change its width as the call graph comes in, and moves nothing.
    // While it is on its way its room is kept, empty: left out, the count
    // stood in its place and jumped aside when the date came, at every
    // file opened — and a file's card grew a row.
    if date_coming {
        facts = facts.push(
            space()
                .width(Length::Fixed(note_action_w("", false, Some(history_room))))
                .height(NOTE_ACTION_H),
        );
    } else {
        facts = facts.push(tipped(
            action(
                Glyph::Clock,
                history_label,
                false,
                Some(history_room),
                true,
                Message::Window(WindowMsg::MarginTabPicked(crate::MarginTab::History)),
            ),
            tr!("History"),
        ));
    }
    // A function's calls: a file's card had the way in too, to a margin
    // tab that follows the function the caret is in and said only "Move
    // the cursor into a function" — on a README as on a module. A type is
    // not called either.
    if matches!(
        of,
        NoteOf::Symbol {
            explained: As::Function(_),
            ..
        }
    ) {
        facts = facts.push(tipped(
            action(
                Glyph::Network,
                calls_label,
                false,
                None,
                true,
                Message::Window(WindowMsg::MarginTabPicked(crate::MarginTab::Calls)),
            ),
            tr!("Calls"),
        ));
    }
    // Its name where the row has room for it; else its icon, named in its
    // tip.
    let ask_words = card_ask_words(width, explain_slot, explain_slot && fix.is_some());
    let ask = action(
        Glyph::AskAi,
        tr!("Ask").into(),
        true,
        None,
        ask_words,
        // A file is asked about by its path alone: "What does `lib.rs` in
        // src/lib.rs do" named it twice.
        Message::Ask(AskMsg::Suggested(match of {
            NoteOf::Symbol { sym, explained } => ask_about(
                &name,
                app.active_viewer().map_or("", |v| v.rel.as_str()),
                explained,
                &sym.kind,
            ),
            NoteOf::File => tr!(
                "What does {file} do, and why is it written this way?",
                file = app.active_viewer().map_or("", |v| v.rel.as_str())
            ),
        })),
    );
    let actions = actions.push(if ask_words {
        Element::from(ask)
    } else {
        chrome_tip(ask, tr!("Ask"), None)
    });
    // Its Explain failed: why, in its place — "Not explained." above it
    // took the room the reason needed, and said what the failure says.
    let mut note = if failed.is_some() {
        Vec::new()
    } else {
        super::explain_view::note_said(app)
    };
    // The reason alone, as a sentence: "Couldn't explain it: couldn't
    // reach…" said it twice, and ran a line longer than a function's card
    // has, its last word — "Settings" — cut in half.
    if let Some(why) = failed {
        let mut chars = why.chars();
        let said = chars
            .next()
            .map(|first| format!("{}{}", first.to_uppercase(), chars.as_str()))
            .unwrap_or_default();
        note.push(
            text(said)
                .size(ts::SMALL)
                .color(theme::danger())
                .wrapping(Wrapping::WordOrGlyph)
                .into(),
        );
    }
    let said = scrollable(Column::with_children(note).spacing(6).width(Fill))
        .id(super::note_said_id())
        .direction(thin_scroll())
        .style(theme::overlay_scrollbar)
        .height(Fill);
    // Each row runs on to a second line only where the margin is too
    // narrow for it. Their icons line up with the text above: the buttons
    // reach out into the card's padding by their own.
    let foot = column![
        facts.wrap().vertical_spacing(2),
        actions.wrap().vertical_spacing(2)
    ]
    .spacing(2);
    let inset = iced::padding::left(NOTE_ACTION_PAD_X);
    container(
        column![
            container(
                column![
                    note_head(name, meta, code, true, note_room(width), back),
                    said
                ]
                .spacing(6),
            )
            .padding(inset)
            .height(Fill),
            foot,
        ]
        .spacing(10),
    )
    .width(Fill)
    .height(Fill)
    // The design's 12 and 14, inside the edge iced draws in the card's box.
    .padding(Padding {
        top: 12.0 + NOTE_EDGE,
        right: 14.0 + NOTE_EDGE,
        bottom: 12.0 + NOTE_EDGE,
        left: 14.0 + NOTE_EDGE - NOTE_ACTION_PAD_X,
    })
    .style(theme::note_card)
    .into()
}

/// What Ask is asked about the symbol `name` of the file `rel`: of a
/// function, what it does; of a theorem, what it says; of a document's
/// section, what it is there for; of a type — or an instance, an axiom —
/// what it is for.
pub(crate) fn ask_about(
    name: &str,
    rel: &str,
    explained: crate::explain::As,
    kind: &str,
) -> String {
    use crate::explain::As;
    match explained {
        As::Function(_) if kind == "theorem" => tr!(
            "What does `{name}` in {file} state, and how does its proof work?",
            name = name,
            file = rel
        ),
        As::Function(_) if kind == clew_core::passages::kind::DEFINITION => tr!(
            "What does `{name}` in {file} define, and what is it used for?",
            name = name,
            file = rel
        ),
        As::Function(_) if clew_core::passages::is_passage(kind) => tr!(
            "What does `{name}` in {file} say, and what part does it play in the whole?",
            name = name,
            file = rel
        ),
        As::Function(_) => tr!(
            "What does `{name}` in {file} do, and why is it written this way?",
            name = name,
            file = rel
        ),
        As::Type(_) => tr!(
            "What is `{name}` in {file} for, and why is it written this way?",
            name = name,
            file = rel
        ),
    }
}

/// A symbol's kind as a note's head says it: in words, not the outline's
/// "fn" — Lean's by what Lean calls them.
pub(crate) fn kind_in_words(lang: Option<&str>, kind: &str) -> &'static str {
    use clew_core::passages;
    let lean = lang == Some("lean");
    match kind {
        "method" => tr!("method"),
        "theorem" => tr!("theorem"),
        "inductive" => tr!("inductive type"),
        "struct" if lean => tr!("structure"),
        "struct" => tr!("struct"),
        "class" => tr!("class"),
        "enum" => tr!("enum"),
        "union" => tr!("union"),
        "interface" => tr!("interface"),
        "trait" => tr!("trait"),
        "mixin" => tr!("mixin"),
        "type" => tr!("type"),
        "table" => tr!("table"),
        "view" => tr!("view"),
        "instance" => tr!("instance"),
        "axiom" => tr!("axiom"),
        "example" => tr!("example"),
        "constant" | "static" => tr!("constant"),
        "macro" if lean => tr!("notation"),
        "macro" => tr!("macro"),
        "trigger" => tr!("trigger"),
        passages::kind::HEADING => tr!("section"),
        passages::kind::DEFINITION => tr!("definition"),
        passages::kind::ASSUMPTION => tr!("assumption"),
        passages::kind::EXAMPLE => tr!("example"),
        passages::kind::REMARK => tr!("remark"),
        passages::kind::EXERCISE => tr!("exercise"),
        passages::kind::PROOF => tr!("proof"),
        passages::kind::ALGORITHM => tr!("algorithm"),
        passages::kind::SLIDE => tr!("slide"),
        passages::kind::FIGURE => tr!("figure"),
        passages::kind::TABLE => tr!("table"),
        passages::kind::LISTING => tr!("listing"),
        passages::kind::EQUATION => tr!("equation"),
        passages::kind::WORK => tr!("cited work"),
        passages::kind::ENVIRONMENT => tr!("environment"),
        // What a LaTeX file defines is called with a backslash, and known
        // as a command.
        "function" if lang == Some("latex") => tr!("command"),
        "impl" | "extension" | "module" => {
            match clew_core::outline::block_word(lang.unwrap_or_default(), kind) {
                "extension" => tr!("extension"),
                "implementation" => tr!("implementation"),
                "library" => tr!("library"),
                "namespace" => tr!("namespace"),
                _ => tr!("module"),
            }
        }
        _ => tr!("function"),
    }
}

/// One of a raised note's actions: its icon, and its words where `words`
/// (else its icon alone, for a tip to name). `room`: the width its words
/// keep whatever they say — a date or a count that comes in after the card
/// is drawn, or changes from one file to the next, reflowed the actions
/// under it: "Ask" ran on to a second line once the date came, and back, a
/// flash at every file.
pub(crate) fn note_action<'a>(
    glyph: Glyph,
    label: String,
    accent: bool,
    room: Option<f32>,
    words: bool,
    msg: Message,
) -> super::press::Press<'a> {
    let font = note_action_font;
    let msg = super::heard::said(&label, msg);
    let label = if words { label } else { String::new() };
    let tint = if accent {
        theme::accent()
    } else {
        theme::fg_muted()
    };
    let width = room.map_or(iced::Length::Shrink, |room| {
        let own = super::steady::width_of(&label, NOTE_ACTION_SIZE, font(accent));
        iced::Length::Fixed(room.max(own).ceil())
    });
    // A button lays its content out at its top: the row is given the
    // button's height to sit in the middle of.
    button(
        row![
            container(glyph::icon(glyph, tint, 13.0))
                .width(Length::Fixed(13.0))
                .height(Length::Fixed(13.0)),
            text(label)
                .size(NOTE_ACTION_SIZE)
                .font(font(accent))
                .color(tint)
                .wrapping(Wrapping::None)
                .width(width),
        ]
        .spacing(6)
        .height(Fill)
        .align_y(iced::Center),
    )
    .style(theme::icon_button(false))
    .height(NOTE_ACTION_H)
    .padding([0.0, NOTE_ACTION_PAD_X])
    .on_press(msg)
}

/// What a note's Explain does now.
pub(crate) enum Explains<'a> {
    /// Pressed, it sends this; named by the tip where the pointer rests,
    /// when it has one.
    Now(Box<Message>, Option<&'a str>),
    /// It is being written: the sparkle turns, and nothing is pressed.
    Busy,
    /// Not to be pressed now: it stays, faded.
    Not,
}

/// A note's Explain, in every state it has, in the one place: pressed;
/// being written, fainter, its sparkle turning; or faded, with no hint
/// over it. It went away while another note was written and came
/// back, the card a row shorter meanwhile.
pub(crate) fn note_explain<'a>(
    label: &str,
    state: Explains<'a>,
    room: Option<f32>,
) -> Element<'a, Message> {
    let font = note_action_font;
    // An action's place, held by one that is not pressed now.
    let still = |icon: Element<'a, Message>, face: iced::Font, color: iced::Color| {
        container(
            row![
                icon,
                text(label.to_string())
                    .size(NOTE_ACTION_SIZE)
                    .font(face)
                    .color(color)
                    .wrapping(Wrapping::None)
                    .width(room.map_or(Length::Shrink, |room| Length::Fixed(room.ceil()))),
            ]
            .spacing(6)
            .height(Fill)
            .align_y(iced::Center),
        )
        .height(NOTE_ACTION_H)
        .padding([0.0, NOTE_ACTION_PAD_X])
    };
    match state {
        Explains::Busy => still(
            super::meter::spinning(Glyph::Sparkle, theme::accent(), 13.0),
            font(false),
            theme::dim(),
        )
        .into(),
        Explains::Not => {
            let faded = super::toolbar::DISABLED_OPACITY;
            still(
                container(glyph::icon_faded(
                    Glyph::Sparkle,
                    theme::accent(),
                    13.0,
                    faded,
                ))
                .width(Length::Fixed(13.0))
                .height(Length::Fixed(13.0))
                .into(),
                font(true),
                theme::with_alpha(theme::accent(), faded),
            )
            .into()
        }
        Explains::Now(msg, tip) => {
            let explain = note_action(Glyph::Sparkle, label.to_string(), true, room, true, *msg);
            match tip {
                Some(tip) => chrome_tip(explain, tip, None),
                None => explain.into(),
            }
        }
    }
}

/// How much of the margin's foot the notes keep clear of: Voice's pill
/// floats over it while it shows — a raised note low in the view had its
/// date, its callers and Ask under it.
fn notes_foot(app: &App) -> f32 {
    if super::askfloat::pill_shown(app) {
        super::askfloat::PILL_H + super::askfloat::ASK_MARGIN + NOTE_GAP
    } else {
        0.0
    }
}

/// A raised note's actions: their text size, height, and the padding either
/// side of what they say.
const NOTE_ACTION_SIZE: f32 = ts::BODY;
const NOTE_ACTION_H: f32 = 26.0;
pub(crate) const NOTE_ACTION_PAD_X: f32 = 7.0;

/// What the margin tells the reader to do to have something to show: in a
/// document, whose parts are sections, not "a function".
pub(crate) fn into_a_function(file: Option<&std::path::Path>) -> &'static str {
    if file.is_some_and(crate::highlight::is_document) {
        tr!("Move the Cursor Into a Section")
    } else {
        tr!("Move the Cursor Into a Function")
    }
}

/// The margin's Calls: who calls the function the caret is in, and what it
/// calls — each a jump — or what to do to see them.
fn margin_calls(app: &App) -> Element<'_, Message> {
    use crate::explain::Node;
    // A figure, a formula, a cited work has no explanation of its own, and
    // is what a reader asks of a paper: where it is referred to.
    let item = app.caret_item_node();
    let node = item.as_ref().or_else(|| {
        app.proj
            .explain
            .view
            .as_ref()
            .filter(|n| matches!(n, Node::Function { .. }))
    });
    // Each of its empty states under the tab's own icon.
    let Some(node) = node else {
        let file = app.active_viewer().map(|v| v.abs.as_path());
        return compact_empty_state(Glyph::Network, into_a_function(file));
    };
    let rows = call_flow_rows(app, node);
    // Nothing calls it and it calls nothing — or the graph does not have
    // it: said. The tab was blank but for "Open the Call Hierarchy", which
    // opened a hierarchy as empty.
    if rows.is_empty() {
        let document =
            matches!(node, Node::Function { file, .. } if crate::highlight::is_document(file));
        let none = match document {
            true => tr!("No References"),
            false => tr!("No Calls"),
        };
        return compact_empty_state(Glyph::Network, none);
    }
    let known = matches!(
        node,
        Node::Function { file, name, ordinal }
            if app.proj.project_calls.graph.id_of_key(file, name, *ordinal).is_some()
    );
    // The whole tree of them, in the sidebar's Call Hierarchy: over the
    // rows, where it is seen — it stood under the last of them, off the
    // foot of a long list — and by that view's own name and icon.
    let hierarchy = known.then(|| {
        margin_action(
            glyph::icon(Glyph::Network, theme::fg_muted(), 14.0),
            tr!("Call Hierarchy"),
            tr!("Call Hierarchy"),
            Some(Message::Calls(CallsMsg::OfFunction)),
        )
    });
    scrollable(
        Column::new()
            .push(hierarchy)
            .push(Column::with_children(rows).spacing(8).width(Fill))
            .spacing(2)
            .padding(MARGIN_PAD),
    )
    .direction(thin_scroll())
    .style(theme::overlay_scrollbar)
    .height(Fill)
    .into()
}

/// One of a margin tab's own actions, over its lists: its icon and its
/// name, a row as the lists' are. With no message it is not to be pressed
/// now: it stays, faded, and no hint over it says why — a tip telling the
/// reader what to do was one more thing to read. `said`: the name voice
/// presses it by, where its words alone are another control's too.
fn margin_action<'a>(
    icon: Element<'a, Message>,
    title: &'a str,
    said: &str,
    msg: Option<Message>,
) -> Element<'a, Message> {
    let words = text(title).size(ts::BODY).color(if msg.is_some() {
        theme::fg()
    } else {
        theme::with_alpha(theme::fg(), super::toolbar::DISABLED_OPACITY)
    });
    let face = row![
        container(icon)
            .width(Length::Fixed(14.0))
            .height(Length::Fixed(14.0)),
        words
    ]
    .spacing(8)
    .align_y(iced::Center);
    let inset = [6.0, super::explain_view::SECTION_INSET];
    match msg {
        Some(msg) => button(face)
            .style(theme::menu_row)
            .width(Fill)
            .padding(inset)
            .on_press(super::heard::said(said, msg))
            .into(),
        None => container(face).width(Fill).padding(inset).into(),
    }
}

/// The margin's History: the commits that made the file being read, newest
/// first — each a way into Time Travel at it — and, under them, the ways
/// into how the function and the line came to be. It was four links, two
/// of them the header's own Diff and Time Travel again.
/// The margin's Goals, for a Lean file: what the Lean server says where the
/// cursor is — the goals left there, each with its hypotheses and what is
/// to be shown, or the type a term there must have — and the file's
/// messages on that line (an error, `#eval`'s and `#check`'s output), as
/// Lean's own infoview shows them, kept up as the cursor moves.
fn margin_goals(app: &App) -> Element<'_, Message> {
    use clew_core::lsp::client::LeanGoal;
    let note = |s: String| -> Element<'_, Message> {
        container(
            text(s)
                .size(ts::SMALL)
                .color(theme::dim())
                .wrapping(Wrapping::WordOrGlyph),
        )
        .padding([6, 10])
        .into()
    };
    let code = |s: String, color: iced::Color| -> Element<'_, Message> {
        container(
            text(s)
                .size(ts::SMALL)
                .font(crate::fonts::CODE)
                .color(color)
                .wrapping(Wrapping::WordOrGlyph),
        )
        .padding([2, 10])
        .into()
    };
    let Some(v) = app.active_viewer() else {
        return note(String::new());
    };
    let line = v.caret.map_or(0, |(l, _)| l);
    let mut rows = GoalRows::default();
    let snapshot = match app.proj.link.lsp_snapshots.get("lean") {
        Some(Ok(snapshot)) => Some(snapshot),
        _ => None,
    };
    // Mathlib's build, where the project wants it and it is not there:
    // without it Lean builds all of Mathlib itself, for hours, the first
    // time a file importing it is checked.
    let link = |label: &'static str, msg: Message| -> Element<'_, Message> {
        container(
            button(text(label).size(ts::SMALL).color(theme::accent()))
                .style(theme::icon_button(false))
                .padding([3, 6])
                .on_press(super::heard::said(label, msg)),
        )
        .padding([0, 4])
        .into()
    };
    let get = || Message::Proof(crate::ProofMsg::GetMathlibCache);
    // Mathlib's build cache saves hours: said above the goals, as what it
    // is, with its way on and a way to put it by — on the pane's own
    // ground, a hairline under it, not in a box of its own.
    let card = |title: String, body: String, actions: Vec<Element<'static, Message>>| {
        let mut col = column![
            text(title)
                .size(ts::BODY)
                .font(crate::fonts::UI_MEDIUM)
                .color(theme::fg())
                .wrapping(Wrapping::WordOrGlyph),
            text(body)
                .size(ts::SMALL)
                .color(theme::dim())
                .wrapping(Wrapping::WordOrGlyph),
        ]
        .spacing(4);
        if !actions.is_empty() {
            col = col.push(iced::widget::Row::with_children(actions).spacing(6).wrap());
        }
        column![
            container(col)
                .padding([10.0, super::explain_view::SECTION_INSET])
                .width(Fill),
            hairline()
        ]
    };
    // The form's buttons, as every card of choices has them.
    let action = |label: &'static str, msg: Message, primary: bool| -> Element<'static, Message> {
        if primary {
            super::form::primary(label, Some(msg)).into()
        } else {
            super::form::action(label, Some(msg)).into()
        }
    };
    match &app.proj.mathlib {
        crate::app::proof::MathlibCache::Missing => {
            rows = rows.push(card(
                tr!("Mathlib isn't compiled here").into(),
                tr!("Without its build cache, Lean compiles all of Mathlib itself, which takes hours. The cache downloads in minutes.").into(),
                vec![
                    action(tr!("Get Mathlib's Build Cache"), get(), true),
                    action(
                        tr!("Not Now"),
                        Message::Proof(crate::ProofMsg::DismissMathlibCache),
                        false,
                    ),
                ],
            ));
        }
        crate::app::proof::MathlibCache::Getting(said) => {
            rows = rows.push(card(
                tr!("Getting Mathlib's build cache…").into(),
                if said.is_empty() {
                    tr!("lake exe cache get is downloading Mathlib's compiled files.").into()
                } else {
                    said.clone()
                },
                Vec::new(),
            ));
        }
        crate::app::proof::MathlibCache::Failed(why) => {
            rows = rows.push(card(
                tr!("Could not get Mathlib's build cache").into(),
                why.clone(),
                vec![
                    action(tr!("Try Again"), get(), true),
                    action(
                        tr!("Not Now"),
                        Message::Proof(crate::ProofMsg::DismissMathlibCache),
                        false,
                    ),
                ],
            ));
        }
        _ => {}
    }
    // The folder opened is a folder of a Lake project's, whose lakefile is
    // above it: Lean finds none of the project's modules from here. Said,
    // with the folder to open — asked about as any folder opened is.
    if let Some(Some(outer)) = &app.proj.lean_outer {
        let name = outer
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| outer.display().to_string());
        let open = tr!("Open {folder}", folder = name);
        rows = rows.push(card(
            tr!("This folder is part of a Lake project").into(),
            tr!(
                "Its lakefile is in {folder}, above the folder open here, so Lean can't find the project's modules. Open {folder} to check them.",
                folder = outer.display()
            ),
            vec![
                super::form::primary(
                    &open,
                    // In the place of the folder open here, which it is
                    // the right one for: not beside it, in another window.
                    Some(Message::Project(crate::ProjectMsg::OpenInstead(
                        outer.clone(),
                    ))),
                )
                .into(),
            ],
        ));
    }
    // Math Notation's switch, beside the first heading it acts under.
    let switched = std::cell::Cell::new(false);
    let math_heading = |label: &str| -> Element<'_, Message> {
        if switched.replace(true) {
            return super::explain_view::section_header(label);
        }
        // Capitals stand a pixel over the middle of their line: the
        // switch is set to their middle, not the line's (`LIFT` under
        // it) — and the heading keeps the height of one with no switch,
        // its words where that one's are (12 over them, 4 under).
        const SIDE: f32 = 18.0;
        const LIFT: f32 = 2.0;
        let spare = (SIDE + LIFT - ts::CAPTION * 1.3) / 2.0;
        let switch = container(super::proof::math_toggle(app, SIDE, 12.0)).padding(Padding {
            bottom: LIFT,
            ..Padding::ZERO
        });
        container(
            row![super::explain_view::section_label(label), switch]
                .spacing(6)
                .align_y(iced::Center),
        )
        .padding(Padding {
            top: 12.0 - spare,
            right: super::explain_view::SECTION_INSET,
            bottom: 4.0 - spare,
            left: super::explain_view::SECTION_INSET,
        })
        .into()
    };
    let goals = app.proj.lean_goals.as_ref().filter(|g| g.abs == v.abs);
    // An answer for another line while this one is asked, and Lean has not
    // checked this far yet: its goals are not this line's, and may not be
    // for minutes — how far Lean has got is said instead.
    let behind = snapshot
        .and_then(|s| s.checking(&v.abs))
        .filter(|at| *at < line);
    // Nor is a request that ran out of time before Lean got to the line:
    // asked again once it does, how far it has got is said meanwhile.
    let answer = goals.and_then(|g| {
        g.answer
            .as_ref()
            .filter(|(at, got)| !(behind.is_some() && ((g.asking && *at != line) || got.is_err())))
    });
    // Inside a proof Lean's goals say what is assumed and what is to be
    // shown: the statement would say the first of them twice, and push
    // the rest down the margin.
    let proving = matches!(
        app.proj.link.lsp.get("lean"),
        Some(crate::LspSlot::Ready(_))
    ) && matches!(answer, Some((_, Ok(Some(LeanGoal::Tactic(..))))));
    // What the declaration at the cursor states, read from the file:
    // there before Lean has started, and with no Lean at all.
    let statement = app
        .proj
        .lean_statement
        .as_ref()
        .filter(|s| s.abs == v.abs && !proving && s.statement.is_some());
    if let Some(statement) = statement {
        rows = rows.push(math_heading(tr!("Statement")));
        rows = rows.push(
            container(
                Column::with_children(super::proof::statement_rows(app, statement)).spacing(2),
            )
            .padding([2, 10]),
        );
    }
    // What the Lean server is doing — starting, waiting to be allowed,
    // failed, refused — is the status bar's to say, where each state opens
    // the page that lists the servers: the tab does not say it again. It
    // shows what there is with no Lean, the statement at the cursor, and
    // with nothing its empty state — but for a server on its way, which
    // is waited for with nothing said.
    match app.proj.link.lsp.get("lean") {
        Some(crate::LspSlot::Ready(_)) => {}
        Some(crate::LspSlot::Starting) => return goals_scroll(rows),
        Some(
            crate::LspSlot::AwaitingConsent
            | crate::LspSlot::Failed(_)
            | crate::LspSlot::Unsupported(_)
            | crate::LspSlot::Declined(_),
        ) => return goals_or_none(rows),
        // Stopped while `lake exe cache get` puts Mathlib's build in place.
        None if matches!(
            app.proj.mathlib,
            crate::app::proof::MathlibCache::Getting(_)
        ) =>
        {
            rows = rows.push(note(
                tr!("The Lean server starts again once Mathlib's build cache is in place.").into(),
            ));
            return goals_scroll(rows);
        }
        // Not started, which nobody is asked to do: Clew starts Lean's
        // server itself, when a Lean file is opened and when this tab wants
        // one (`App::sync_lean_goals`). On its way — the project's choices
        // still read, its host asked — it is waited for like one starting;
        // with none coming, there is nothing of Lean's to show.
        None => {
            let coming = app.proj.inflight.choices_loading
                || app.proj.inflight.deferred_lsp.iter().any(|l| l == "lean")
                || app.lsp_awaiting("lean") != crate::Awaiting::Nothing;
            return match coming {
                true => goals_scroll(rows),
                false => goals_or_none(rows),
            };
        }
    }
    // Lean says the file's imports changed since it read them: it checks
    // nothing more of it until the file is restarted — the one way on, a
    // click away, where Lean's own words named a command to find.
    let stale = snapshot.is_some_and(|s| {
        s.diagnostics(&v.abs)
            .iter()
            .any(|d| d.message.contains("Imports are out of date"))
    });
    // Restarted and not yet checked again: not offered twice. That it is
    // being checked is the status bar's to say.
    let checked = snapshot.map_or(0, |s| s.diag_version);
    let restarting = app
        .proj
        .lean_restarting
        .as_ref()
        .is_some_and(|(abs, at)| *abs == v.abs && *at == checked);
    if stale && !restarting {
        rows = rows.push(note(
            tr!("This file's imports changed since Lean read them. Restart the file to check it against them.")
                .into(),
        ));
        rows = rows.push(link(
            tr!("Restart File"),
            Message::Proof(crate::ProofMsg::RestartFile),
        ));
    }
    // What failed in the imports — an import that does not build, a
    // package not there — stops the file being checked: said wherever the
    // cursor is, as it was only under the import's own line.
    let header = lean_header_end(v);
    if line >= header
        && !restarting
        && let Some(snapshot) = snapshot
    {
        let failed: Vec<&clew_core::lsp::client::Diag> = snapshot
            .diagnostics(&v.abs)
            .iter()
            .filter(|d| {
                d.severity == 1 && d.line < header && !d.message.contains("Imports are out of date")
            })
            .collect();
        if !failed.is_empty() {
            rows = rows.push(super::explain_view::section_header(tr!(
                "Errors in the Imports"
            )));
            for d in failed {
                rows = rows.push(code(d.message.trim().to_string(), theme::danger()));
            }
        }
    }
    // Lean stopped checking the file — its worker died, out of memory or
    // in a crash — and checks nothing more of it until it is restarted:
    // said as checking, it read "checking line 3" for good.
    if !restarting && let Some(at) = snapshot.and_then(|s| s.stopped(&v.abs)) {
        rows = rows.push(note(tr!(
            "Lean stopped checking this file at line {line}. Restart the file to check it again.",
            line = at + 1
        )));
        rows = rows.push(link(
            tr!("Restart File"),
            Message::Proof(crate::ProofMsg::RestartFile),
        ));
    }
    // A term's expected type, as a goal's rows are drawn.
    let expected = |ty: &str| -> Element<'_, Message> {
        let lead = crate::app::leanmath::Lead::None;
        container(super::proof::math_row(
            app,
            &lead,
            &app.lean_math.expected(ty),
            theme::fg(),
            None,
            false,
        ))
        .padding([2, 10])
        .into()
    };
    // Not answered: asked this moment, or Lean has not checked as far as
    // the line — which the status bar says ("checking Basic.lean").
    // Nothing is said of the wait here, and nothing of there being none.
    let waiting = answer.is_none();
    match answer {
        None => {}
        Some((_, Err(e))) => {
            rows = rows.push(note(tr!(
                "The Lean server gave no goals here: {error}",
                error = crate::i18n::message(e)
            )))
        }
        // Nothing at the cursor: what else the tab holds — the statement
        // over it, the line's messages — is what there is to show.
        Some((_, Ok(None))) => {}
        Some((at, Ok(Some(LeanGoal::Tactic(left, term))))) => {
            rows = rows.push(math_heading(&tr!("Goals at Line {line}", line = at + 1)));
            if left.is_empty() {
                // Said of a `sorry` too: none left, not "complete".
                rows = rows.push(note(tr!("No goals left here.").into()));
            } else {
                rows = rows.push(
                    container(
                        Column::with_children(super::proof::goal_rows(app, left, None)).spacing(2),
                    )
                    .padding([2, 10]),
                );
            }
            // The term the cursor is on, in the proof: the type it is to
            // have, as Lean's own view shows beside the goals — where it
            // is not the goal said above.
            if let Some(ty) = term.as_ref().filter(|t| !left.contains(t)) {
                rows = rows.push(super::explain_view::section_header(tr!("Expected Type")));
                rows = rows.push(expected(ty));
            }
        }
        Some((at, Ok(Some(LeanGoal::Term(ty))))) => {
            rows = rows.push(math_heading(&tr!(
                "Expected Type at Line {line}",
                line = at + 1
            )));
            rows = rows.push(expected(ty));
        }
    }
    // What Lean says of the line: an error, a warning, `#eval`'s answer.
    if let Some(snapshot) = snapshot {
        let said: Vec<&clew_core::lsp::client::Diag> = snapshot
            .diagnostics(&v.abs)
            .iter()
            .filter(|d| d.line <= line && line <= d.end_line.max(d.line))
            .collect();
        if !said.is_empty() {
            rows = rows.push(super::explain_view::section_header(&tr!(
                "Messages on Line {line}",
                line = line + 1
            )));
            for d in said {
                let color = match d.severity {
                    1 => theme::danger(),
                    2 => theme::warning(),
                    _ => theme::fg(),
                };
                rows = rows.push(code(d.message.trim().to_string(), color));
            }
        }
    }
    if waiting {
        return goals_scroll(rows);
    }
    goals_or_none(rows)
}

/// The Goals tab's rows — or, with none, that there are none: said as the
/// margin's other tabs say theirs, two words under the tab's own icon. It
/// was a paragraph on where to put the cursor.
fn goals_or_none(rows: GoalRows<'_>) -> Element<'_, Message> {
    if rows.any {
        goals_scroll(rows)
    } else {
        compact_empty_state(Glyph::Turnstile, tr!("No Goals"))
    }
}

/// The Goals tab's rows, and whether there is any.
struct GoalRows<'a> {
    rows: Column<'a, Message>,
    any: bool,
}

impl Default for GoalRows<'_> {
    fn default() -> Self {
        Self {
            rows: Column::new().spacing(2),
            any: false,
        }
    }
}

impl<'a> GoalRows<'a> {
    fn push(mut self, row: impl Into<Element<'a, Message>>) -> Self {
        self.rows = self.rows.push(row);
        self.any = true;
        self
    }
}

/// The Goals tab's rows, scrolled as the margin's other tabs scroll theirs,
/// inside the same edge.
fn goals_scroll(rows: GoalRows<'_>) -> Element<'_, Message> {
    let rows = rows.rows;
    scrollable(rows.padding(MARGIN_PAD))
        .direction(thin_scroll())
        .style(theme::overlay_scrollbar)
        .height(Fill)
        .into()
}

/// Where a Lean file's header ends: the line after its `module`,
/// `prelude` and `import`s, and the comments and blank lines among them.
/// What fails there stops the whole file being checked.
fn lean_header_end(v: &crate::editor::viewer::Viewer) -> usize {
    let mut in_comment = false;
    for i in 0..v.line_count().min(2000) {
        let line = v.source_line(i).unwrap_or("").trim();
        if in_comment {
            in_comment = !line.contains("-/");
            continue;
        }
        if let Some(rest) = line.strip_prefix("/-") {
            in_comment = !rest.contains("-/");
            continue;
        }
        let header = line.is_empty()
            || line.starts_with("--")
            || line == "prelude"
            || line == "module"
            || [
                "import ",
                "public import ",
                "meta import ",
                "private import ",
            ]
            .iter()
            .any(|p| line.starts_with(p));
        if !header {
            return i;
        }
    }
    v.line_count()
}

fn margin_history(app: &App) -> Element<'_, Message> {
    // Its rows counted from 1, as voice picks them ("open the second").
    super::heard::list();
    let Some(v) = app.active_viewer() else {
        return slot();
    };
    let commits = match app
        .proj
        .margin_history
        .as_ref()
        .filter(|(abs, _)| *abs == v.abs)
        .map(|(_, got)| got)
    {
        // Being read: the mark where the commits will stand, once the wait
        // has lasted — and nothing else. The tab's links stood over it,
        // and went down the tab under the pointer as the commits came.
        None | Some(None) => {
            return container(
                container(super::late::working(&("margin-history", &v.abs)))
                    .padding([6.0, super::explain_view::SECTION_INSET]),
            )
            .padding(MARGIN_PAD)
            .into();
        }
        // No repository: said as the History view says it — git's own
        // "fatal: not a git repository (or any of the parent directories)"
        // stood here, over links that could only fail.
        Some(Some(Err(e))) if e.contains("not a git repository") => {
            return compact_empty_state(Glyph::Branch, tr!("Not a Git Repository"));
        }
        // Why it could not be read, in git's words, under what failed.
        Some(Some(Err(e))) => {
            return center(
                column![
                    glyph::icon(Glyph::Branch, theme::empty_state_icon(), 22.0),
                    text(tr!("Could Not Read the History"))
                        .size(ts::SMALL)
                        .color(theme::dim())
                        .align_x(iced::Center),
                    text(crate::i18n::message(e))
                        .size(ts::CAPTION)
                        .color(theme::dim())
                        .align_x(iced::Center)
                        .wrapping(Wrapping::WordOrGlyph),
                ]
                .spacing(8)
                .align_x(iced::Center)
                .max_width(240),
            )
            .padding(16)
            .into();
        }
        // A file no commit holds: that alone, in the tab's middle. What
        // the tab offers is all of commits, and there are none.
        Some(Some(Ok(commits))) if commits.is_empty() => {
            return compact_empty_state(Glyph::Branch, tr!("No Commits for This File"));
        }
        Some(Some(Ok(commits))) => commits,
    };

    // What only this tab offers, over its commits where each is seen and
    // keeps its place: the function's own history, and all of the file's.
    // (They were links under the last commit, with "Why Is This Here?" —
    // which is the code's own menu's, on the line it asks about.)
    // Of the function the caret is in — not of the one the notes show,
    // which a folder's card or another file's may have taken. With the
    // caret in no function, or in one no commit holds, it stays, faded.
    let travel = (app.caret_fn_node().is_some() && app.caret_function_uncommitted().is_none())
        .then_some(Message::TimeTravel(TimeTravelMsg::Start { symbol: true }));
    let mut rows = Column::new().spacing(2);
    // Short names, for a margin's width: "This Function Through Time" and
    // "History of This File" ran most of the way across it.
    let travel_said = crate::i18n::lookup(app.travel_scope_name());
    rows = rows.push(margin_action(
        if travel.is_some() {
            glyph::icon(Glyph::TimeTravel, theme::fg_muted(), 14.0)
        } else {
            glyph::icon_faded(
                Glyph::TimeTravel,
                theme::fg_muted(),
                14.0,
                super::toolbar::DISABLED_OPACITY,
            )
        },
        travel_said,
        travel_said,
        travel,
    ));
    // All of the file's commits, in the History view: beyond the margin's
    // own list, with what each changed beside this file. By that view's
    // name and icon, as the Calls tab's Call Hierarchy is; voice presses
    // it by its whole name, the sidebar's History being "History" too.
    rows = rows.push(margin_action(
        glyph::icon(Glyph::Branch, theme::fg_muted(), 14.0),
        tr!("History"),
        tr!("History of This File"),
        Some(Message::History(crate::HistoryMsg::Show {
            path: Some(v.rel.clone()),
        })),
    ));

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    // Whose commits these are: the file's — with the caret in a function
    // they read as the function's own, and some never touched it. A
    // heading as the Calls tab's are.
    rows = rows.push(super::explain_view::section_header(tr!(
        "Commits to This File"
    )));
    // Under each commit's subject who made it, their face before their
    // name, and when at the row's end: the History view's row. As one
    // sentence ("dd5d208 by Ruta Tang, 17 minutes ago") it began with an id
    // nobody reads a list by; the commit pressed says its own, over its
    // code.
    let room = margin_w(app)
        - MARGIN_PAD.left
        - MARGIN_PAD.right
        - 2.0 * super::explain_view::SECTION_INSET
        - 2.0;
    for c in commits {
        rows = rows.push(
            button(
                column![
                    text(c.subject.clone())
                        .size(ts::BODY)
                        .color(theme::fg())
                        .wrapping(Wrapping::WordOrGlyph),
                    super::face::who_when(
                        &app.proj.faces,
                        &c.author,
                        crate::i18n::ago(c.time, now),
                        room,
                    ),
                ]
                .spacing(4),
            )
            .style(theme::menu_row)
            .width(Fill)
            .padding([6.0, super::explain_view::SECTION_INSET])
            .on_press(super::heard::row(
                || c.subject.clone(),
                Message::TimeTravel(TimeTravelMsg::StartAt { sha: c.sha.clone() }),
            )),
        );
    }
    scrollable(rows.padding(MARGIN_PAD))
        .direction(thin_scroll())
        .style(theme::overlay_scrollbar)
        .height(Fill)
        .into()
}

/// The padding round each of the margin's tabs that lists (Calls, History,
/// Goals): one edge for all of them, their words then starting where the
/// section headings' do. Each set its own (12, 8, none), and a tab's words
/// moved as the tab was changed.
const MARGIN_PAD: Padding = Padding {
    top: 2.0,
    right: 8.0,
    bottom: 8.0,
    left: 8.0,
};

/// A 1px horizontal divider spanning the panel width.
pub(crate) fn hairline() -> Element<'static, Message> {
    container(space().width(Fill).height(1))
        .width(Fill)
        .height(1)
        .style(|_: &iced::Theme| iced::widget::container::Style {
            background: Some(theme::hairline().into()),
            ..Default::default()
        })
        .into()
}

/// Why a file in the language `lang_key` has an empty outline, where that is
/// no fault of the file's: its language's query does not compile (a grammar
/// bump broke it). It used to read as a file with no symbols, silently.
pub(crate) fn broken_outline(lang_key: Option<&str>) -> Option<String> {
    use crate::highlight::{Lang, tags_query};
    let lang = lang_key.and_then(Lang::from_key)?;
    outline_broken_by(tags_query(lang).map(|_| ()))
}

/// [`broken_outline`] given how the language's outline query came out.
pub(crate) fn outline_broken_by(query: Result<(), crate::highlight::QueryError>) -> Option<String> {
    use crate::highlight::QueryError;
    match query {
        Err(QueryError::Invalid(e)) => Some(tr!(
            "The outline isn't available because its query doesn't compile ({error}).",
            error = e
        )),
        Err(QueryError::Unsupported) | Ok(()) => None,
    }
}

/// Which of an outline's rows are listed when only some are `wanted` — by
/// a search, by the view's filter: each of those, and what holds it — a
/// method found stays under its class or its `impl`.
pub(crate) fn outline_kept(
    entries: &[crate::app::OutlineEntry],
    wanted: impl Fn(&crate::app::OutlineEntry) -> bool,
) -> Vec<bool> {
    use crate::app::OutlineEntry;
    let mut shown = vec![false; entries.len()];
    // The rows holding the one looked at, outermost first: each with how
    // deep it sits.
    let mut holders: Vec<(usize, usize)> = Vec::new();
    for (at, entry) in entries.iter().enumerate() {
        let (OutlineEntry::Group { depth, .. } | OutlineEntry::Symbol { depth, .. }) = *entry;
        while holders.last().is_some_and(|(_, held)| *held >= depth) {
            holders.pop();
        }
        if wanted(entry) {
            shown[at] = true;
            for (holder, _) in &holders {
                shown[*holder] = true;
            }
        }
        holders.push((at, depth));
    }
    shown
}

/// One symbol's row of an outline: the open file's, or a file's in the
/// project's list.
pub(crate) struct OutlineRow<'a, 'k> {
    pub name: std::borrow::Cow<'a, str>,
    /// Its kind as shown ([`shown_kind`]).
    pub kind: &'k str,
    /// How deep it sits under what holds it.
    pub depth: usize,
    /// Whether it is read through and ticked off: it then has its circle.
    pub read_through: bool,
    pub understood: bool,
    /// Whether the reader is in it now.
    pub is_current: bool,
    /// What its circle sends.
    pub tick: Message,
    /// What the row sends: the way to its line.
    pub press: Message,
    /// How wide the row is: its name is cut to what that leaves it.
    pub room: f32,
    /// What is said under its name.
    pub under: Vec<Element<'a, Message>>,
}

/// An outline's row for a symbol ([`OutlineRow`]): what kind of thing it
/// is, its circle to tick once understood, and its name — the whole of it
/// pressed to go to its line.
pub(crate) fn outline_symbol_row<'a>(of: OutlineRow<'a, '_>) -> Element<'a, Message> {
    let OutlineRow {
        name,
        kind,
        depth,
        read_through,
        understood,
        is_current,
        tick,
        press,
        room,
        under,
    } = of;
    let indent = outline_indent(depth);
    let said = name.clone();
    // Cut where the row's band ends, the whole of it where the pointer
    // rests: a long name ran on past the band to the sidebar's edge, and
    // was sliced there mid-letter.
    let shown = super::steady::cut(
        &name,
        outline_words_room(room, indent),
        ts::BASE,
        crate::fonts::UI,
    );
    let cut = shown != name.as_ref();
    // Understood symbols dim, so the outline shows at a glance what's left.
    // At a tree row's size, as the Files view's names are.
    let shown = text(shown)
        .size(ts::BASE)
        .color(if understood {
            theme::dim()
        } else {
            theme::fg()
        })
        .wrapping(Wrapping::None);
    let shown: Element<'a, Message> = if cut {
        super::toolbar::tip_at(shown, name.into_owned(), None, tooltip::Position::Bottom)
    } else {
        shown.into()
    };
    let label = row![
        // Its kind on the chip a kind is said on, in the tree's column.
        super::chrome::kind_column(super::chrome::kind_chip(short_kind(kind), kind)),
        shown,
    ]
    .spacing(OUTLINE_KIND_GAP)
    .align_y(iced::Center);
    // The leading "understood" toggle sits inside the row — a button
    // of its own, which takes its own press before the row's — so the
    // row's band, and its hover, run across the whole of it rather
    // than starting after it.
    let (cg, gcolor) = if understood {
        (Glyph::CheckCircle, theme::accent())
    } else {
        (Glyph::Circle, theme::dim())
    };
    let toggle = button(glyph::icon(cg, gcolor, 13.0))
        .style(theme::icon_button(false))
        .padding([4, 4])
        .on_press(super::heard::said_to(tr!("Understood"), &said, tick));
    // It says what it does where the pointer rests: here, where it is
    // first seen, it said nothing.
    let toggle: Element<'a, Message> = if read_through {
        super::toolbar::tip_at(
            toggle,
            if understood {
                tr!("Mark Not Understood")
            } else {
                tr!("Mark Understood")
            },
            None,
            tooltip::Position::Bottom,
        )
    } else {
        // A field or a constant: no circle, its room kept so the names
        // stay in line.
        space()
            .width(OUTLINE_TOGGLE_W)
            .height(OUTLINE_TOGGLE_W)
            .into()
    };
    let has_under = !under.is_empty();
    // The circle and the name centred on one line, what is said of the
    // symbol under it: top-aligned beside the whole column, the circle
    // sat 3 below the name it belongs to. The line a tree row's
    // height, as the Files, Calls and Imports rows are: the outline's
    // were three short of them.
    // With something said under the name, the line is only as tall as its
    // circle, and the room a tree row's height gave it goes over and under
    // the two together: the name centred in a whole row's height stood as
    // far from its own sentence as that sentence did from the next name,
    // and nothing said which name a sentence was of.
    let (line_h, over, under_it) = if has_under {
        (OUTLINE_TOGGLE_W, OUTLINE_PAIR_OVER, OUTLINE_PAIR_UNDER)
    } else {
        (super::sidebar::TREE_ROW_H, 0.0, 0.0)
    };
    button(
        column![
            // Its indent as the line's own margin: a part of the line, it
            // took the line's gap after it once it had a width — a first
            // level 14 in, the rest 12 each.
            row![toggle, label.width(Fill)]
                .spacing(OUTLINE_ROW_GAP)
                .padding(iced::padding::left(indent))
                .height(line_h)
                .align_y(iced::Center),
        ]
        .extend(under),
    )
    .style(theme::list_row(is_current))
    .width(Fill)
    // Its circle at the sidebar's line for words, under the section's
    // name.
    .padding(Padding {
        top: over,
        right: OUTLINE_ROW_END,
        bottom: under_it,
        left: 0.0,
    })
    .on_press(super::heard::row(move || said.into_owned(), press))
    .into()
}

/// How tall an outline row is drawn ([`outline_symbol_row`]): a tree
/// row's height, or — with a summary said under its name — the name's line
/// and the summary's, with the room over and under the pair.
pub(crate) fn outline_row_h(said_under: bool) -> f32 {
    if said_under {
        // The summary's line: a caption's, at the default leading.
        OUTLINE_PAIR_OVER + OUTLINE_TOGGLE_W + ts::CAPTION * 1.3 + OUTLINE_PAIR_UNDER
    } else {
        super::sidebar::TREE_ROW_H
    }
}

/// The open file's outline, in the Progress view: its symbols, each to
/// jump to, and what is read through with its circle to tick — those the
/// view's search names, when something is typed in it.
pub(crate) fn outline_content(app: &App) -> Element<'_, Message> {
    let Some(v) = app.active_viewer() else {
        return space().into();
    };
    // Nothing to tick off: a file with no symbols, or of data, whose keys
    // are the Outline's to list.
    let ticks = |s: &crate::outline::Symbol| crate::notes::is_read_through(&s.kind, &s.name);
    let is_data = v
        .lang_key
        .is_some_and(|lang| !crate::highlight::is_code(lang));
    if v.symbols.is_empty() || (is_data && !v.symbols.iter().any(ticks)) {
        return match broken_outline(v.lang_key) {
            Some(why) => compact_empty_state(Glyph::ListChecks, why),
            None => super::sidebar::empty_state(Glyph::ListChecks, tr!("No Symbols"), "", None),
        };
    }
    // The symbol the reading cursor is currently inside, to highlight its row.
    let current = match &app.proj.explain.view {
        Some(crate::explain::Node::Function {
            file,
            name,
            ordinal,
        }) if *file == v.abs => Some((name.as_str(), crate::explain::As::Function(*ordinal))),
        Some(crate::explain::Node::Type {
            file,
            name,
            ordinal,
        }) if *file == v.abs => Some((name.as_str(), crate::explain::As::Type(*ordinal))),
        _ => None,
    };
    // Rebuilt on every repaint, so nothing below may scan a whole list per
    // symbol (that was quadratic: ~100 ms a frame on a file with thousands of
    // symbols). What each is explained as comes from one pass, and what is
    // ticked in this file is indexed by symbol once — the first entry for a
    // name wins, as with `notes::find`.
    let explained = crate::explain::explained_as(&v.abs, &v.symbols);
    let keys = crate::notes::note_keys(&v.symbols);
    let mut notes: std::collections::HashMap<&str, &crate::notes::Note> =
        std::collections::HashMap::new();
    for n in app.proj.notes.iter().filter(|n| n.rel == v.rel) {
        notes.entry(n.symbol.as_str()).or_insert(n);
    }
    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    // A Rust file's `impl` blocks head their items, and every row sits as
    // deep as what holds it: a method under its class or its `impl`.
    let groups = app.outline_groups(v);
    let entries = crate::app::outline_entries(&v.symbols, &groups);
    let words: Vec<String> = app
        .proj
        .progress_query
        .split_whitespace()
        .map(str::to_lowercase)
        .collect();
    // Whether the reader has ticked a symbol (kept by its name, so the
    // tick follows the symbol across edits and re-scans; by what it is
    // inside too, where the file has two of the name).
    let ticked = |index: usize| {
        notes
            .get(keys[index].as_str())
            .is_some_and(|n| n.understood)
    };
    // What the view's search names, of what its filter leaves: those to
    // tick, or those ticked.
    use crate::ReadFilter;
    let filter = app.proj.progress_filter;
    let shown = if words.is_empty() && filter == ReadFilter::All {
        vec![true; entries.len()]
    } else {
        outline_kept(&entries, |entry| {
            let (said, fits) = match *entry {
                crate::app::OutlineEntry::Group { group, .. } => (
                    groups[group].label.to_lowercase(),
                    filter == ReadFilter::All,
                ),
                crate::app::OutlineEntry::Symbol { index, .. } => {
                    let symbol = &v.symbols[index];
                    let read = crate::notes::is_read_through(&symbol.kind, &symbol.name);
                    let fits = match filter {
                        ReadFilter::All => true,
                        ReadFilter::ToDo => read && !ticked(index),
                        ReadFilter::Done => read && ticked(index),
                    };
                    (symbol.name.to_lowercase(), fits)
                }
            };
            fits && words.iter().all(|word| said.contains(word.as_str()))
        })
    };
    if !shown.contains(&true) {
        return super::sidebar::progress_none(filter, !words.is_empty());
    }
    for (entry, _) in entries.into_iter().zip(shown).filter(|(_, shown)| *shown) {
        let (index, depth) = match entry {
            crate::app::OutlineEntry::Group { group, depth } => {
                let g = &groups[group];
                rows.push(outline_group_row(
                    app,
                    g,
                    depth,
                    holds_nothing(&v.symbols, g),
                ));
                continue;
            }
            crate::app::OutlineEntry::Symbol { index, depth } => (index, depth),
        };
        let (symbol, explained, key) = (&v.symbols[index], explained[index], &keys[index]);
        let indent = outline_indent(depth);
        let is_current = current.is_some()
            && current == explained.map(|explained| (symbol.name.as_str(), explained));

        // Annotate each function, method and type with its one-line
        // explanation, turning the outline into a table of contents that
        // says what each symbol does. (A type had none here: Explain All
        // writes one for each, and a class stood bare among its explained
        // methods. And a switch in the View menu hid them, "Outline
        // Summaries": left from summaries once drawn in the code, it showed
        // nothing unless this list was on screen.)
        let node = explained.map(|explained| explained.node(&v.abs, &symbol.name));
        let summary = node.and_then(|node| {
            app.proj
                .explain
                .cache
                .get(&node)
                .filter(|c| !crate::explain::is_error_summary(&c.summary))
                .map(|c| crate::app::shown_summary(c).into_owned())
        });

        // What is said under the name — its summary — beginning where the
        // name does and ending where it may: it stood a few pixels further
        // in, two left edges in one row. (The reader's note on it stood here
        // too, and its pencil at the row's end: notes are the Notes view's,
        // written where the code is.)
        let mut under: Vec<Element<'_, Message>> = Vec::new();
        let room = app.sidebar_width - 2.0 * super::sidebar::SIDE_PAD;
        // What a row's second line has: its words cut to it with an
        // ellipsis — cut at 52 characters, then at the panel's edge, they
        // ended mid-word; cut to more than the line had, the ellipsis
        // itself was sliced to two dots.
        let line_room = outline_words_room(room, indent);
        let fit = |s: &str| super::steady::cut(s, line_room, ts::CAPTION, crate::fonts::UI);
        if let Some(full) = summary {
            // A one-line table-of-contents entry: the first sentence, truncated
            // with an ellipsis and clipped so it never wraps or overflows the
            // panel. The complete explanation shows in a bubble on hover.
            let clean = strip_backticks(&full);
            let one_line = fit(&first_sentence(&clean));
            let line = container(
                text(one_line)
                    .size(ts::CAPTION)
                    .color(theme::dim())
                    .wrapping(Wrapping::None),
            )
            .clip(true)
            .width(Fill)
            .padding(iced::padding::left(outline_name_x(indent)));
            // In the tooltip every control's is drawn in.
            under.push(super::toolbar::tip_wrapped(
                line,
                clean,
                tooltip::Position::Bottom,
            ));
        }
        rows.push(outline_symbol_row(OutlineRow {
            name: std::borrow::Cow::Borrowed(symbol.name.as_str()),
            kind: shown_kind(&v.symbols, index),
            depth,
            read_through: crate::notes::is_read_through(&symbol.kind, &symbol.name),
            understood: ticked(index),
            is_current,
            tick: Message::Reading(ReadingMsg::NoteToggleUnderstood {
                rel: v.rel.clone(),
                symbol: key.clone(),
            }),
            press: Message::Editor(EditorMsg::OutlineJump(symbol.line)),
            room,
            under,
        }));
    }

    // The wrapping column must be Fill so the scrollable has a bounded height to
    // scroll within — otherwise it grows to its content and never scrolls (which
    // made long outlines like main.rs's 224 symbols un-navigable).
    // Its rows' bands stand in from the sidebar's edges as the Files view's
    // do, under the views' switch: they ran from edge to edge.
    scrollable(Column::with_children(rows).width(Fill).padding(Padding {
        top: 0.0,
        right: super::sidebar::SIDE_PAD,
        bottom: 0.0,
        left: super::sidebar::SIDE_PAD,
    }))
    .id(outline_scroll_id())
    .direction(thin_scroll())
    .style(theme::overlay_scrollbar)
    .height(Fill)
    .into()
}

/// How far an outline row at `depth` stands in: a step per level, four at
/// most, so a deep item keeps room for its name.
pub(crate) fn outline_indent(depth: usize) -> f32 {
    depth.min(4) as f32 * OUTLINE_INDENT_STEP
}

/// One level of an outline's indent.
const OUTLINE_INDENT_STEP: f32 = 12.0;

/// The room an outline row's understood circle takes.
const OUTLINE_TOGGLE_W: f32 = 21.0;
/// The gap between an outline row's circle and its words.
const OUTLINE_ROW_GAP: f32 = 2.0;
/// The room an outline row's kind takes ("fn"), and the gap before the
/// name after it.
pub(crate) const OUTLINE_KIND_W: f32 = super::chrome::KIND_COLUMN;
pub(crate) const OUTLINE_KIND_GAP: f32 = super::chrome::KIND_COLUMN_GAP;
/// The room an outline row keeps after its words, inside its band.
pub(crate) const OUTLINE_ROW_END: f32 = 8.0;
/// The room over and under an outline row's name and what is said under
/// it, inside its band: the name where a row of one line has it, the
/// sentence close under it, and as much under the two as over them — the
/// row as tall as it was with the name alone in a tree row's height.
const OUTLINE_PAIR_OVER: f32 = 4.0;
const OUTLINE_PAIR_UNDER: f32 = 6.0;

/// Where an outline row's name begins, from the row's left edge, `indent`
/// in: what is said under the name begins there too.
fn outline_name_x(indent: f32) -> f32 {
    indent + OUTLINE_TOGGLE_W + OUTLINE_ROW_GAP + OUTLINE_KIND_W + OUTLINE_KIND_GAP
}

/// What a row `room` wide has for its name, and for the line under it:
/// from where the name begins to where the row's words end.
fn outline_words_room(room: f32, indent: f32) -> f32 {
    (room - outline_name_x(indent) - OUTLINE_ROW_END).max(40.0)
}

/// The outline's row heading a Rust `impl` block's items — `impl Display
/// for Point` — as deep as what holds it, and as tall as an item's row: a
/// jump to the block's line. It has no circle or pencil: a block is not
/// read and ticked off, its items are.
/// The kind symbol `index` is shown as: a function whose innermost holder
/// is a class is that class's method — Python's `def` in a `class` was
/// listed "fn" and named a "function", while a Rust `impl`'s and a
/// JavaScript class's were methods.
pub(crate) fn shown_kind(symbols: &[crate::outline::Symbol], index: usize) -> &str {
    let Some(sym) = symbols.get(index) else {
        return "";
    };
    if sym.kind != "function" {
        return &sym.kind;
    }
    let holder = symbols
        .iter()
        .enumerate()
        .filter(|(i, s)| {
            *i != index && s.line <= sym.line && s.end_line >= sym.end_line && s.end_line > s.line
        })
        .max_by_key(|(i, s)| (s.line, *i));
    match holder {
        Some((_, h)) if matches!(h.kind.as_str(), "class" | "struct" | "interface" | "trait") => {
            "method"
        }
        _ => &sym.kind,
    }
}

/// Whether an `impl` block holds none of the outline's items:
/// `impl Eq for P {}` heads no rows.
fn holds_nothing(
    symbols: &[crate::outline::Symbol],
    group: &clew_core::outline::ImplBlock,
) -> bool {
    !symbols
        .iter()
        .any(|s| s.line >= group.line && s.line <= group.end_line)
}

fn outline_group_row<'a>(
    app: &App,
    group: &clew_core::outline::ImplBlock,
    depth: usize,
    empty: bool,
) -> Element<'a, Message> {
    let indent = outline_indent(depth);
    let room = outline_words_room(app.sidebar_width - 2.0 * super::sidebar::SIDE_PAD, indent);
    let shown = super::steady::cut(&group.label, room, ts::BASE, crate::fonts::UI);
    // Cut ("From<HashMap<…") — the whole of it where the pointer rests.
    let cut = shown != group.label;
    let label = row![
        // An empty one stays, quieter: it says what the type implements,
        // with nothing under it to read.
        super::chrome::kind_column(if empty {
            super::chrome::kind_chip_faint(short_kind(group.kind))
        } else {
            super::chrome::kind_chip(short_kind(group.kind), group.kind)
        }),
        text(shown)
            .size(ts::BASE)
            .color(if empty {
                theme::dim()
            } else {
                theme::fg_muted()
            })
            .wrapping(Wrapping::None),
    ]
    .spacing(OUTLINE_KIND_GAP)
    .align_y(iced::Center);
    // As tall as an item's line: a tree row's.
    let face = row![
        space().width(OUTLINE_TOGGLE_W).height(OUTLINE_TOGGLE_W),
        container(label).width(Fill),
    ]
    .spacing(OUTLINE_ROW_GAP)
    .padding(iced::padding::left(indent))
    .height(super::sidebar::TREE_ROW_H)
    .align_y(iced::Center);
    let word = match group.kind {
        "instance" => "instance",
        _ => "impl",
    };
    let name = format!("{word} {}", group.label);
    let whole = name.clone();
    let row = button(face)
        .style(theme::list_row(false))
        .width(Fill)
        .padding(iced::padding::right(OUTLINE_ROW_END))
        .on_press(super::heard::row(
            move || name.clone(),
            Message::Editor(EditorMsg::OutlineJump(group.line)),
        ));
    if cut {
        super::toolbar::tip_at(row, whole, None, tooltip::Position::Bottom)
    } else {
        row.into()
    }
}

/// A commit's id as the reader sees it: git's own seven characters, the same
/// in Time Travel's header, its History rows and blame (the header said
/// eight, the rows seven: one commit, two names).
pub(crate) fn short_sha(sha: &str) -> String {
    sha.chars().take(7).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Python class's `def` is shown a method; a module's, and one
    /// nested in a method, a function.
    #[test]
    fn a_def_in_a_class_is_shown_a_method() {
        let src = "def top():\n    pass\n\n\
                   class Desk:\n    def lend(self):\n        def helper():\n            pass\n        return helper\n";
        let symbols = crate::outline::extract(src, "python");
        let kind = |name: &str| {
            let i = symbols.iter().position(|s| s.name == name).unwrap();
            shown_kind(&symbols, i)
        };
        assert_eq!(kind("top"), "function");
        assert_eq!(kind("lend"), "method");
        assert_eq!(kind("Desk"), "class");
        if symbols.iter().any(|s| s.name == "helper") {
            assert_eq!(kind("helper"), "function", "{symbols:?}");
        }
    }

    /// `impl Eq for P {}` holds nothing; `impl P { fn new() }` holds its
    /// method, one line or many.
    #[test]
    fn an_impl_with_no_items_is_told_from_one_with_some() {
        let src = "struct P;\nimpl Eq for P {}\nunsafe impl Send for P {\n}\n\
                   impl P {\n    fn new() -> Self { P }\n}\nimpl Clone for P { fn clone(&self) -> P { P } }\n";
        let symbols = crate::outline::extract(src, "rust");
        let groups = clew_core::outline::rust_impl_blocks(src);
        let empty: Vec<bool> = groups.iter().map(|g| holds_nothing(&symbols, g)).collect();
        assert_eq!(empty, [true, true, false, false], "{groups:?}");
    }

    /// One commit has one short name: git's seven characters, wherever it
    /// shows.
    #[test]
    fn a_commit_is_named_by_seven_characters() {
        assert_eq!(short_sha("8145b2fa0c1d"), "8145b2f");
        assert_eq!(short_sha("8145"), "8145");
    }

    /// E2-10: a diff line's width counts what is drawn — tabs at the reader's
    /// tab width, CJK and emoji as two columns, combining marks as none.
    #[test]
    fn display_columns_follow_the_drawn_text() {
        assert_eq!(display_cols("abc"), 3);
        assert_eq!(display_cols("\tx"), TAB_COLS + 1);
        assert_eq!(display_cols("数据"), 4);
        assert_eq!(display_cols("😀"), 2);
        assert_eq!(display_cols("e\u{301}"), 1);
        assert_eq!(display_cols(""), 0);
    }

    /// E2-5: a diff is prepared for the view once, when it arrives: its
    /// runs of one kind joined (tabs expanded, blank lines kept a space
    /// wide), its widest drawn line counted — the view used to redo both for
    /// up to 8000 lines on every repaint — and at most `MAX_DIFF_ROWS` lines.
    #[test]
    fn diff_rows_are_as_wide_as_the_widest_drawn_line() {
        use crate::git::{DiffKind, DiffLine};
        let line = |kind, text: &str| DiffLine {
            kind,
            text: text.into(),
        };
        let d = crate::DiffState::new(
            std::path::PathBuf::from("/p/a.rs"),
            "a.rs".into(),
            vec![
                line(DiffKind::Context, "ab"),
                line(DiffKind::Context, ""),
                line(DiffKind::Add, "数据库"),
                line(DiffKind::Add, "\tx"),
                line(DiffKind::Remove, "gone"),
            ],
        );
        // Widest: 3 CJK = 6 columns.
        assert_eq!(d.max_cols, 6);
        let runs: Vec<(DiffKind, &str)> =
            d.runs.iter().map(|r| (r.kind, r.text.as_str())).collect();
        assert_eq!(
            runs,
            [
                (DiffKind::Context, "ab\n "),
                (DiffKind::Add, "数据库\n    x"),
                (DiffKind::Remove, "gone"),
            ]
        );
        // + 1 of slack, at 7 px, + 18 px padding.
        assert_eq!(row_width(d.max_cols, 7.0, 18.0), 7.0 * 7.0 + 18.0);
        assert_eq!(row_width(0, 7.0, 18.0), 7.0 + 18.0);
        let long = crate::DiffState::new(
            std::path::PathBuf::from("/p/a.rs"),
            "a.rs".into(),
            (0..MAX_DIFF_ROWS + 5)
                .map(|_| line(DiffKind::Add, "+"))
                .collect(),
        );
        assert_eq!(long.runs[0].text.lines().count(), MAX_DIFF_ROWS);
    }

    #[test]
    fn diff_text_expands_tabs_and_keeps_blank_lines_tall() {
        assert_eq!(diff_display_text(""), " ");
        assert_eq!(
            diff_display_text("\tx"),
            format!("{}x", " ".repeat(TAB_COLS))
        );
        assert_eq!(diff_display_text("+ok"), "+ok");
        // A line of nothing but a `\r` (from a `\r\r\n` end) is a blank line.
        assert_eq!(diff_display_text("\r"), " ");
        // A direction control is drawn as U+FFFD, a column it took none of:
        // the row is as wide as what is drawn, so its tail can be scrolled
        // to.
        let line = "+a\u{2066}\u{2066}\u{2066}b".to_string();
        let diff = crate::DiffState::new(
            "/p/a.rs".into(),
            "a.rs".into(),
            vec![crate::git::DiffLine {
                kind: crate::git::DiffKind::Add,
                text: line,
            }],
        );
        // Its `+` is drawn in a column of its own, not in the line.
        assert_eq!(diff.max_cols, 5);
    }

    /// A diff reads as code does: git's headers are not drawn, a hunk is a
    /// quiet line naming where it is, each line has its numbers before and
    /// after and its mark apart, and the code is coloured as the editor
    /// colours it. It was git's raw text — `diff --git`, `index`,
    /// `@@ -10,2 +10,3 @@` — in one colour per kind.
    #[test]
    fn a_diff_reads_as_code_does() {
        use crate::git::{DiffKind, DiffLine};
        let line = |kind, text: &str| DiffLine {
            kind,
            text: text.into(),
        };
        let d = crate::DiffState::new(
            std::path::PathBuf::from("/p/src/main.rs"),
            "src/main.rs".into(),
            vec![
                line(DiffKind::Header, "diff --git a/src/main.rs b/src/main.rs"),
                line(DiffKind::Header, "index 1a2b3c..4d5e6f 100644"),
                line(DiffKind::Header, "--- a/src/main.rs"),
                line(DiffKind::Header, "+++ b/src/main.rs"),
                line(DiffKind::Hunk, "@@ -10,2 +10,2 @@ fn main() {"),
                line(DiffKind::Context, "    let x = 1;"),
                line(DiffKind::Remove, "-    println!(\"old\");"),
                line(DiffKind::Add, "+    println!(\"new\");"),
            ],
        );
        let kinds: Vec<DiffKind> = d.runs.iter().map(|r| r.kind).collect();
        assert_eq!(
            kinds,
            [
                DiffKind::Hunk,
                DiffKind::Context,
                DiffKind::Remove,
                DiffKind::Add
            ]
        );
        assert!(d.runs.iter().all(|r| !r.text.contains("diff --git")));
        assert_eq!(d.runs[0].text, "⋯ 9 unchanged lines   fn main() {");
        assert_eq!(d.runs[1].gutter, "10 10");
        assert_eq!(d.runs[2].gutter, "11   ");
        assert_eq!(d.runs[3].gutter, "   11");
        assert_eq!(d.runs[2].marks, "−");
        assert_eq!(d.runs[3].marks, "+");
        assert_eq!(d.runs[3].text, "    println!(\"new\");");
        // Coloured: the string is a string.
        assert!(
            d.runs[3]
                .spans
                .iter()
                .any(|(t, s)| t.contains("new") && s.is_some()),
            "{:?}",
            d.runs[3].spans
        );
        // A hunk git names no place for: lines hidden before it.
        let bare = crate::DiffState::new(
            std::path::PathBuf::from("/p/a.txt"),
            "a.txt".into(),
            vec![
                line(DiffKind::Hunk, "@@ -12 +12 @@"),
                line(DiffKind::Add, "+x"),
            ],
        );
        assert_eq!(bare.runs[0].text, "⋯ 11 unchanged lines");
        // Between two hunks: the lines after the first one's last and before
        // the second's first.
        let two = crate::DiffState::new(
            std::path::PathBuf::from("/p/a.txt"),
            "a.txt".into(),
            vec![
                line(DiffKind::Hunk, "@@ -2,3 +2,3 @@"),
                line(DiffKind::Context, " b"),
                line(DiffKind::Remove, "-c"),
                line(DiffKind::Add, "+C"),
                line(DiffKind::Context, " d"),
                line(DiffKind::Hunk, "@@ -20,2 +20,2 @@"),
                line(DiffKind::Remove, "-t"),
                line(DiffKind::Add, "+T"),
                line(DiffKind::Context, " u"),
            ],
        );
        let gaps: Vec<&str> = two
            .runs
            .iter()
            .filter(|r| r.kind == DiffKind::Hunk)
            .map(|r| r.text.as_str())
            .collect();
        assert_eq!(gaps, ["⋯ 1 unchanged line", "⋯ 15 unchanged lines"]);
        // A hunk with nothing of the file now in it ("+3,0") sits after line
        // 3: lines 1 to 3 are what it hides.
        let after = crate::DiffState::new(
            std::path::PathBuf::from("/p/a.txt"),
            "a.txt".into(),
            vec![
                line(DiffKind::Hunk, "@@ -4,2 +3,0 @@"),
                line(DiffKind::Remove, "-d"),
                line(DiffKind::Remove, "-e"),
            ],
        );
        assert_eq!(after.runs[0].text, "⋯ 3 unchanged lines");
        assert_eq!(bare.runs[1].gutter, "   12");
        // One from the first line hides nothing before it, so says nothing:
        // a `⋯` sat over line 1. Lines after its last change are hidden
        // where the file goes on — and only then.
        let top = || {
            crate::DiffState::new(
                std::path::PathBuf::from("/p/a.txt"),
                "a.txt".into(),
                vec![
                    line(DiffKind::Hunk, "@@ -1,2 +1,3 @@"),
                    line(DiffKind::Context, " a"),
                    line(DiffKind::Add, "+b"),
                    line(DiffKind::Context, " c"),
                ],
            )
        };
        assert_eq!(
            top().runs[0].kind,
            DiffKind::Context,
            "{:?}",
            top().runs[0].text
        );
        assert_eq!(top().last_new, 3);
        assert!(!top().hides_tail(), "the file's length unknown");
        assert!(!top().of_file("a\nb\nc\n").hides_tail());
        assert!(top().of_file("a\nb\nc\nd\ne\n").hides_tail());
        assert_eq!(
            top().of_file("a\nb\nc\nd\ne\n").tail_said.as_deref(),
            Some("⋯ 2 unchanged lines")
        );
        // Git's "\ No newline at end of file" is no line: not drawn, and
        // the lines after it keep their numbers.
        let marked = crate::DiffState::new(
            std::path::PathBuf::from("/p/a.txt"),
            "a.txt".into(),
            vec![
                line(DiffKind::Hunk, "@@ -1,2 +1,3 @@"),
                line(DiffKind::Context, " a"),
                line(DiffKind::Remove, "-b"),
                line(DiffKind::Context, "\\ No newline at end of file"),
                line(DiffKind::Add, "+b"),
                line(DiffKind::Add, "+c"),
            ],
        );
        assert!(marked.runs.iter().all(|r| !r.text.contains("No newline")));
        assert!(marked.runs.last().unwrap().gutter.ends_with('3'));
        assert_eq!(marked.last_new, 3);
    }

    /// The advance is measured by the text engine, not assumed at 0.6 em —
    /// the engine answers, and what the diff uses is that answer (a range
    /// check alone admitted the 0.6 em fallback) — and repeated asks for one
    /// size agree.
    #[test]
    fn the_monospace_advance_is_measured() {
        let measured =
            measured_mono_advance(13.0).expect("the text engine measures the monospace face");
        assert_eq!(mono_advance(13.0), measured);
        assert!(
            measured > 13.0 * 0.3 && measured < 13.0,
            "implausible advance {measured}"
        );
        assert_eq!(mono_advance(13.0), measured);
        assert!(mono_advance(26.0) > measured);
    }
}
