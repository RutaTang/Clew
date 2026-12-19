//! Input modals (breakpoint/note), why panel, and the finder.

use super::*;
// Explicit macro imports shadow the glob from `super`, disambiguating
// iced's column!/row! from the prelude macros of the same name.
use iced::widget::row;

/// Pitch of the finder's result rows: a row and the gap under it. Fixed so
/// the key handler can compute where the selected row sits in the list and
/// scroll it into view.
pub(crate) const FINDER_ROW_H: f32 = 39.0;
/// The gap between the list's rows (and headings), inside their pitch.
const FINDER_ROW_GAP: f32 = 1.0;
/// What a finder row has inside it to lay its parts in: the panel less its
/// border, the list's padding and the row's own (the scrollbar floats in
/// the list's padding, clear of the rows' text).
const FINDER_ROW_INNER_W: f32 = super::chrome::FINDER_W - 2.0 - 2.0 * 6.0 - 2.0 * 10.0;
/// A file row's icon, and the gap between its parts.
const FILE_ICON_W: f32 = 15.0;
const FILE_ROW_GAP: f32 = 11.0;
/// The gap between a symbol's name and its kind after it.
const SYMBOL_TAG_GAP: f32 = 6.0;
/// Height of a heading over a group of the command bar's suggestions.
pub(crate) const FINDER_HEAD_H: f32 = 29.0;
/// Size of a command bar row's detail (a symbol's file and line): the
/// file picker's folder beside a name.
const BAR_DETAIL_SIZE: f32 = ts::SMALL;
/// Height of the finder's query row, over its results.
const FINDER_INPUT_H: f32 = 52.0;
/// The command bar's corners, as the design rounds them.
const FINDER_RADIUS: f32 = 12.0;

/// Modal to set a breakpoint's condition — the program only stops there when the
/// expression is true. Empty condition sets a plain breakpoint.
pub(crate) fn bp_condition_modal<'a>(
    app: &'a App,
    edit: &'a (std::path::PathBuf, usize, String),
) -> Element<'a, Message> {
    let (path, line, draft) = edit;
    prompt_modal(Prompt {
        question: None,
        title: tr!(
            "Break at {location} When…",
            location = format!("{}:{}", rel_of(app, path), line)
        ),
        placeholder: tr!("e.g. i == 3"),
        value: draft,
        input_id: bp_condition_input_id(),
        on_input: |v| Message::Debug(DebugMsg::BpConditionInput(v)),
        submit: Message::Debug(DebugMsg::BpConditionSet),
        // With no condition, what it does: "Set" silently made a plain
        // breakpoint of an empty condition.
        submit_label: if draft.trim().is_empty() {
            tr!("Set Without Condition")
        } else {
            tr!("Set")
        },
        cancel: Message::Debug(DebugMsg::BpConditionCancel),
        // A breakpoint already there can be taken away where its condition
        // is: the dialog offered only to set one.
        needs_value: false,
        remove: app
            .debug
            .breakpoints
            .get(path)
            .is_some_and(|m| m.contains_key(line))
            .then(|| {
                (
                    tr!("Remove Breakpoint"),
                    Message::Debug(DebugMsg::BpConditionRemove),
                )
            }),
    })
}

/// The dialog a note on a line is written in. One there already can be
/// taken away from it, as a breakpoint from its own.
pub(crate) fn line_note_modal<'a>(
    app: &'a App,
    edit: &'a (String, usize, String),
) -> Element<'a, Message> {
    let (rel, line, draft) = edit;
    let kept = app
        .proj
        .bookmarks
        .iter()
        .any(|b| b.rel == *rel && b.line == *line);
    prompt_modal(Prompt {
        question: None,
        title: tr!("Note for {location}", location = format!("{rel}:{line}")),
        placeholder: tr!("A short note to your future self"),
        value: draft,
        input_id: note_input_id(),
        on_input: |v| Message::Reading(ReadingMsg::LineNoteInput(v)),
        submit: Message::Reading(ReadingMsg::LineNoteSave),
        submit_label: tr!("Save"),
        cancel: Message::Reading(ReadingMsg::LineNoteCancel),
        needs_value: false,
        remove: kept.then(|| {
            (
                tr!("Remove"),
                Message::Reading(ReadingMsg::LineNoteRemove {
                    rel: rel.clone(),
                    line: *line,
                }),
            )
        }),
    })
}

/// The dialog a note on a symbol is written in.
pub(crate) fn reading_note_modal<'a>(
    app: &'a App,
    edit: &'a (String, String, String),
) -> Element<'a, Message> {
    let (rel, symbol, draft) = edit;
    let kept =
        crate::notes::find(&app.proj.notes, rel, symbol).is_some_and(|n| !n.text.trim().is_empty());
    prompt_modal(Prompt {
        question: None,
        title: tr!("Note on {symbol} in {file}", symbol = symbol, file = rel),
        placeholder: tr!("What you worked out about this symbol"),
        value: draft,
        input_id: note_input_id(),
        on_input: |v| Message::Reading(ReadingMsg::NoteEditInput(v)),
        submit: Message::Reading(ReadingMsg::NoteEditSave),
        submit_label: tr!("Save"),
        cancel: Message::Reading(ReadingMsg::NoteEditCancel),
        needs_value: false,
        remove: kept.then(|| {
            (
                tr!("Remove"),
                Message::Reading(ReadingMsg::NoteRemove {
                    rel: rel.clone(),
                    symbol: symbol.clone(),
                }),
            )
        }),
    })
}

/// Where the "why is this here?" popup opens: under the point it was
/// asked from — the right-click on the line, a line's height clear of it —
/// or, with too little room under it for the popup, over it; asked from no
/// point, near the top of the window.
pub(crate) fn why_placement(app: &App, anchor: Option<f32>) -> Placement {
    let Some(y) = anchor else {
        return Placement::Top(WHY_TOP);
    };
    let clear = app.line_height();
    let floor = app.window_height - STATUSBAR_H;
    if y + clear + WHY_ROOM <= floor {
        Placement::Top(y + clear)
    } else {
        Placement::Bottom((app.window_height - y + clear).max(STATUSBAR_H))
    }
}

/// The least room the popup is opened into under the line: its title, its
/// commits and a few lines of answer.
const WHY_ROOM: f32 = 220.0;

/// The "Why is this here?" popup: the git-grounded explanation of why a line or
/// selection exists, with the commit(s) it cites. Async — the mark of work
/// under way until the answer lands.
pub(crate) fn why_modal<'a>(app: &'a App, bw: &'a crate::BlameWhy) -> Element<'a, Message> {
    let mut col = Column::new()
        .spacing(8)
        .push(text(bw.title.clone()).size(ts::EMPHASIS).color(theme::fg()));
    // The commits it's grounded in.
    for (sha, subject) in &bw.commits {
        col = col.push(
            row![
                text(sha.clone())
                    .size(ts::SMALL)
                    .font(crate::fonts::CODE)
                    .color(theme::accent()),
                text(truncate_ellipsis(subject, 52))
                    .size(ts::SMALL)
                    .color(theme::dim())
                    .wrapping(Wrapping::None),
            ]
            .spacing(8),
        );
    }
    col = col.push(hairline());
    // Waiting: the mark, on a line as tall as the answer's own.
    let body: Element<'_, Message> = if bw.loading {
        super::meter::working_line((theme::PROSE_SIZE * 1.3).ceil())
    } else {
        Column::with_children(render_prepared(app, &bw.prepared))
            .spacing(8)
            .width(Fill)
            .into()
    };
    col = col
        .push(
            scrollable(
                container(body)
                    .width(Fill)
                    .padding(iced::padding::right(super::chrome::BAR_GUTTER)),
            )
            .direction(thin_scroll())
            .style(theme::overlay_scrollbar)
            .height(Length::Shrink),
        )
        .push(
            row![space().width(Fill)]
                // Failed: asked again from here — it offered only Settings
                // and Close — and, for what Settings puts right, the way
                // there, as every such failure has.
                .extend(bw.failed.then(|| {
                    Element::from(
                        button(text(tr!("Try Again")).size(ts::BODY))
                            .style(theme::toolbar_button)
                            .padding([4, 12])
                            .on_press(super::heard::said(
                                tr!("Try Again"),
                                Message::TimeTravel(TimeTravelMsg::BlameWhyAgain),
                            )),
                    )
                }))
                .extend(bw.fix.map(super::panes::settings_fix_button))
                .push(
                    button(text(tr!("Close")).size(ts::BODY))
                        .style(theme::toolbar_button)
                        .padding([4, 12])
                        .on_press(super::heard::said(
                            tr!("Close"),
                            Message::TimeTravel(TimeTravelMsg::BlameWhyClose),
                        )),
                )
                .spacing(6)
                .align_y(iced::Center),
        );

    let panel = container(col)
        .width(WHY_W)
        .max_height(WHY_MAX_H)
        .padding(PROMPT_PAD)
        .style(theme::modal_panel);
    modal(
        panel,
        why_placement(app, bw.anchor),
        Backdrop::Dim(Some(Message::TimeTravel(TimeTravelMsg::BlameWhyClose))),
    )
}

/// The popup of a language's answer about the code under the cursor (a
/// macro's expansion, a Lean goal, a Haskell type), with a way to where it
/// points. The mark of work under way until the answer lands.
pub(crate) fn insight_modal<'a>(app: &'a App, insight: &'a crate::Insight) -> Element<'a, Message> {
    // Waiting: the mark, on a line as tall as the answer's own.
    let body: Element<'_, Message> = if insight.loading {
        super::meter::working_line((theme::PROSE_SIZE * 1.3).ceil())
    } else {
        Column::with_children(render_prepared(app, &insight.prepared))
            .spacing(8)
            .width(Fill)
            .into()
    };
    let mut buttons = row![space().width(Fill)].spacing(8);
    if insight.defined.is_some() {
        buttons = buttons.push(
            button(text(tr!("Open Definition")).size(ts::BODY))
                .style(theme::toolbar_button)
                .padding([4, 12])
                .on_press(super::heard::said(
                    tr!("Open Definition"),
                    Message::Hover(HoverMsg::InsightOpenDefinition),
                )),
        );
    }
    buttons = buttons.push(
        button(text(tr!("Close")).size(ts::BODY))
            .style(theme::toolbar_button)
            .padding([4, 12])
            .on_press(super::heard::said(
                tr!("Close"),
                Message::Hover(HoverMsg::InsightClose),
            )),
    );
    let col = Column::new()
        .spacing(8)
        .push(
            text(insight.title.clone())
                .size(ts::EMPHASIS)
                .color(theme::fg()),
        )
        .push(hairline())
        .push(
            scrollable(
                container(body)
                    .width(Fill)
                    .padding(iced::padding::right(super::chrome::BAR_GUTTER)),
            )
            .direction(thin_scroll())
            .style(theme::overlay_scrollbar)
            .height(Length::Shrink),
        )
        .push(buttons);
    let panel = container(col)
        .width(WHY_W)
        .max_height(WHY_MAX_H)
        .padding(PROMPT_PAD)
        .style(theme::modal_panel);
    modal(
        panel,
        why_placement(app, insight.anchor),
        Backdrop::Dim(Some(Message::Hover(HoverMsg::InsightClose))),
    )
}

// ---------------------------------------------------------------- finder modal

pub(crate) fn finder_modal(app: &App) -> Element<'_, Message> {
    let placeholder = match app.proj.finder.mode {
        _ if app.proj.finder.bar => tr!("Run a Command or Open a File"),
        // A question typed here is offered to Ask: said, as the rest is.
        FinderMode::Files => {
            tr!("Open a file, ask a question, or type > for a command, :123 for a line")
        }
        FinderMode::Symbols => tr!("Go to a Symbol"),
    };
    let glyph = match app.proj.finder.mode {
        FinderMode::Symbols if !app.proj.finder.is_commands() => Glyph::Cube,
        _ => Glyph::Search,
    };
    let input = container(
        row![
            glyph::icon(glyph, theme::dim(), 16.0),
            ts::field_in(
                text_input(placeholder, &app.proj.finder.query)
                    .id(finder_input_id())
                    .on_input({
                        // What is said that names no row is typed in it.
                        super::heard::field(&app.proj.finder.query, |v| {
                            Message::Nav(NavMsg::FinderQueryChanged(v))
                        });
                        |v| Message::Nav(NavMsg::FinderQueryChanged(v))
                    })
                    .on_submit(Message::Nav(NavMsg::FinderConfirm))
                    .style(theme::bare_input),
                FINDER_INPUT_H,
                ts::INTER,
                ts::SUBTITLE,
            ),
        ]
        .spacing(11)
        .align_y(iced::Center),
    )
    .height(Length::Fixed(FINDER_INPUT_H))
    .align_y(iced::Center)
    .padding(Padding {
        top: 0.0,
        right: 12.0,
        bottom: 0.0,
        left: 16.0,
    });

    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    // Its rows a list voice counts down (`heard::row`).
    super::heard::list();
    if app.proj.finder.is_commands() {
        finder_command_rows(app, &mut rows);
    } else if let Some(n) = app.proj.finder.goto_line() {
        // Past the end: where Enter goes, the last line, said as such.
        let last = app.active_viewer().map(|v| v.lines.len().max(1));
        let said = match last {
            Some(last) if n > last => tr!("Go to Line {n} (The Last Line)", n = last),
            _ => tr!("Go to Line {n}", n = n),
        };
        // In the results' size, with the Enter the bar's rows show.
        rows.push(
            container(
                text(format!("↩  {said}"))
                    .size(ts::READING)
                    .color(theme::accent()),
            )
            .padding(8)
            .into(),
        );
    } else if app.proj.finder.is_line_query() {
        // Go to Line before its number: what to type, not the project's
        // files (Enter took the first of them).
        rows.push(
            container(
                text(tr!("Type a Line Number"))
                    .size(ts::READING)
                    .color(theme::dim()),
            )
            .padding(8)
            .into(),
        );
    } else if app.proj.finder.is_home() {
        suggestion_rows(app, &mut rows);
    } else if app.proj.finder.is_bar_search() {
        bar_rows(app, &mut rows);
    } else {
        match app.proj.finder.mode {
            FinderMode::Files => finder_file_rows(app, &mut rows),
            FinderMode::Symbols => finder_symbol_rows(app, &mut rows),
        }
    }
    if rows.is_empty() {
        // In the size of the results it stands for: the mark of work under
        // way while the symbols are still being read, else what was not
        // found, fainter.
        let said: Element<'_, Message> = if !app.proj.finder.is_commands()
            && app.proj.finder.mode == FinderMode::Symbols
            && app.proj.indexing
        {
            super::meter::working_line((ts::READING * 1.3).ceil())
        } else {
            let hint = if app.proj.finder.is_commands() {
                tr!("No Matching Command")
            } else {
                tr!("No Matches")
            };
            text(hint).size(ts::READING).color(theme::dim()).into()
        };
        rows.push(container(said).padding(8).into());
    }

    // Symbols come from the project index: when its caps left files out, the
    // symbol a reader is looking for may simply not be in it — say so under
    // the list (outside it, so row `i` still starts at `i * FINDER_ROW_H`).
    let cap_note: Element<'_, Message> = match index_cap_note(app) {
        Some(note) if app.proj.finder.mode == FinderMode::Symbols => container(
            row![
                glyph::icon(Glyph::Info, theme::fg_muted(), 12.0),
                text(tr!("Index incomplete: {note}", note = note))
                    .size(ts::CAPTION)
                    .color(theme::dim()),
            ]
            .spacing(6)
            .align_y(iced::Center),
        )
        .padding(Padding {
            top: 0.0,
            right: 16.0,
            bottom: 10.0,
            left: 16.0,
        })
        .width(Fill)
        .into(),
        _ => slot(),
    };
    let panel = container(iced::widget::column![
        input,
        hairline(),
        // The design's gap between what the list holds, and no padding
        // inside it: row `i` starts at exactly `i * FINDER_ROW_H` (its
        // height and the gap after it) for `reveal_finder_selection`.
        // Capped so the panel never runs past the window.
        container(
            scrollable(
                Column::with_children(rows)
                    .spacing(FINDER_ROW_GAP)
                    .width(Fill),
            )
            .id(finder_list_id())
            .direction(thin_scroll())
            .style(theme::overlay_scrollbar)
            .height(iced::Length::Shrink),
        )
        .max_height(FINDER_MAX_H - FINDER_INPUT_H - 24.0)
        .padding(6),
        cap_note,
    ])
    .width(FINDER_W)
    .max_height(FINDER_MAX_H)
    // The border is drawn over the panel's edge; what is in it starts inside.
    .padding(1)
    .clip(true)
    .style(theme::modal_panel_rounded(FINDER_RADIUS));

    modal(
        panel,
        Placement::Top(FINDER_TOP),
        Backdrop::Dim(Some(Message::Nav(NavMsg::FinderClosed))),
    )
}

/// One finder result: a fixed-height, full-width button. `pick` opens what
/// the row shows — its target itself, not an index into a list a rescan or a
/// re-index replaces.
fn finder_row<'a>(
    content: impl Into<Element<'a, Message>>,
    selected: bool,
    label: String,
    pick: Message,
) -> Element<'a, Message> {
    // Said by what it shows, or by its place in the list.
    let pick = super::heard::row(move || label, pick);
    button(
        container(content)
            .height(Fill)
            .align_y(iced::alignment::Vertical::Center),
    )
    .style(theme::finder_row(selected))
    .width(Fill)
    .height(Length::Fixed(FINDER_ROW_H - FINDER_ROW_GAP))
    .padding([0, 10])
    .on_press(pick)
    .into()
}

/// A heading over a group of the command bar's suggestions.
fn finder_heading<'a>(title: &'static str) -> Element<'a, Message> {
    // The design's 10 over it and 4 under, in its pitch less the list's gap.
    container(
        text(title)
            .size(ts::SMALL)
            .line_height(ts::normal_line(ts::SMALL))
            .font(crate::fonts::UI_MEDIUM)
            .color(theme::dim()),
    )
    .height(Length::Fixed(FINDER_HEAD_H - FINDER_ROW_GAP))
    .padding(Padding {
        top: 10.0,
        right: 10.0,
        bottom: 4.0,
        left: 10.0,
    })
    .into()
}

/// `name` and the `place` it is in as they share `room` of a row: the name
/// whole and its place cut at its start — but a name so long that its
/// place's last part, its file, would have no room is cut too, at its end.
/// A figure's caption ran past the row and pushed its file out of it.
fn name_and_place(name: &str, place: &str, room: f32) -> (String, String) {
    let font = crate::fonts::UI;
    let place_w = |place: &str| super::steady::width_of(place, ts::SMALL, font);
    let last = place.rsplit_once('/').map(|(_, last)| format!("…/{last}"));
    let least = last.map_or(f32::INFINITY, |last| place_w(&last));
    let kept = least.min(place_w(place)).min(room / 2.0);
    let name = super::steady::cut(name, room - kept, ts::READING, font);
    let left = room - super::steady::width_of(&name, ts::READING, font);
    let place = super::steady::elide_start(place, ts::SMALL, font, left);
    (name, place)
}

/// What a finder row with an icon leaves the words after it, less the gap
/// before what stands at its end.
const FINDER_WORDS_W: f32 = FINDER_ROW_INNER_W - FILE_ICON_W - 2.0 * FILE_ROW_GAP;

/// A row of the command bar: its icon, what it does, a detail, its keys.
fn bar_row<'a>(
    icon: Element<'a, Message>,
    title: String,
    detail: Option<String>,
    keys: Option<String>,
    selected: bool,
    pick: Message,
) -> Element<'a, Message> {
    // What it does in what the rest leaves of the row, its end cut: a name
    // in it (`Ask Clew About "…"`) may be a whole sentence of a text.
    let font = crate::fonts::UI;
    let detail_w = detail
        .as_deref()
        .map(|detail| super::steady::width_of(detail, BAR_DETAIL_SIZE, font));
    let keys_w = keys.as_deref().map(super::toolbar::row_keycap_w);
    let taken = |part: Option<f32>| part.map_or(0.0, |part| part + FILE_ROW_GAP);
    let room = FINDER_WORDS_W + FILE_ROW_GAP - taken(detail_w) - taken(keys_w);
    // Each line on the design's baseline in the row.
    let row_h = FINDER_ROW_H - FINDER_ROW_GAP;
    let detail = detail.map(|detail| {
        ts::set_in(
            text(detail).color(theme::dim()).wrapping(Wrapping::None),
            row_h,
            ts::INTER,
            BAR_DETAIL_SIZE,
        )
    });
    let label = title.clone();
    let title = super::steady::cut(&title, room, ts::READING, font);
    let title = ts::set_in(
        text(title).wrapping(Wrapping::None),
        row_h,
        ts::INTER,
        ts::READING,
    );
    finder_row(
        bar_line(icon, title, None, detail, keys),
        selected,
        label,
        pick,
    )
}

/// A command bar row's parts in their places: its `icon` in the gutter a
/// file's icon takes, its `title` (and a `tag` after it, a symbol's kind),
/// and at the row's end its `detail` and its `keys`. What it has none of
/// takes no room: an empty place for keys kept its gap, and the places of
/// rows with keys and rows without ended 11 apart.
fn bar_line<'a>(
    icon: Element<'a, Message>,
    title: Element<'a, Message>,
    tag: Option<Element<'a, Message>>,
    detail: Option<Element<'a, Message>>,
    keys: Option<String>,
) -> Element<'a, Message> {
    let title = Row::new()
        .push(title)
        .push(tag)
        .spacing(SYMBOL_TAG_GAP)
        .align_y(iced::Center);
    Row::new()
        .push(container(icon).width(FILE_ICON_W))
        .push(container(title).width(Fill))
        .push(detail)
        .push(keys.map(super::toolbar::row_keycap))
        .spacing(FILE_ROW_GAP)
        .align_y(iced::Center)
        .into()
}

/// The command bar with nothing typed: its suggestions, under headings.
fn suggestion_rows<'a>(app: &'a App, rows: &mut Vec<Element<'a, Message>>) {
    use crate::app::palette::Suggestion;
    let enter = if crate::keymap::MAC_KEYS {
        "↩"
    } else {
        "Enter"
    };
    let chord = |action| app.keymap.chord(action).caps();
    let mut group = "";
    for (pos, suggestion) in app.palette_home.iter().enumerate() {
        if suggestion.group() != group {
            group = suggestion.group();
            rows.push(finder_heading(group));
        }
        let (glyph, tint, title, detail, keys) = match suggestion {
            Suggestion::Ask(title) => (
                Glyph::AskAi,
                theme::accent(),
                title.clone(),
                None,
                Some(enter.to_string()),
            ),
            Suggestion::GoToFile => (
                Glyph::File,
                theme::dim(),
                tr!("Go to File…").to_string(),
                None,
                Some(chord(crate::keymap::Action::OpenFile)),
            ),
            Suggestion::Symbol {
                name, file, line, ..
            } => {
                let place = tr!("{file}, line {line}", file = file, line = line);
                let (name, place) = name_and_place(name, &place, FINDER_WORDS_W);
                (Glyph::Braces, theme::dim(), name, Some(place), None)
            }
            Suggestion::Command { title, recent } => {
                let command = app.palette.iter().find(|c| &c.title == title);
                // What uses the AI model is marked so here too, as when
                // typed for: a recent Explain looked like any command.
                let (glyph, tint) = if command.is_some_and(|c| c.spends_ai()) {
                    (Glyph::Sparkle, theme::accent())
                } else {
                    let glyph = match title.as_str() {
                        _ if *recent => Glyph::TimeTravel,
                        "Open Remote…" => Glyph::Remote,
                        "Open Folder…" => Glyph::FolderOpen,
                        _ => Glyph::Prompt,
                    };
                    (glyph, theme::dim())
                };
                (
                    glyph,
                    tint,
                    crate::i18n::lookup(title).to_string(),
                    None,
                    command.and_then(|c| c.keys.clone()),
                )
            }
        };
        rows.push(bar_row(
            glyph::icon(glyph, tint, 15.0),
            title,
            detail,
            keys,
            pos == app.proj.finder.selected,
            Message::Nav(NavMsg::PaletteSuggestion(suggestion.clone())),
        ));
    }
}

/// The command bar with something typed: the commands it matches, then the
/// files.
fn bar_rows<'a>(app: &'a App, rows: &mut Vec<Element<'a, Message>>) {
    let files = app
        .proj
        .project
        .as_ref()
        .map(|p| &p.files[..])
        .unwrap_or(&[]);
    for (pos, &idx) in app.proj.finder.results.iter().enumerate() {
        let selected = pos == app.proj.finder.selected;
        if let Some(command) = app.palette.get(idx) {
            // What uses the AI model is marked so: a typed "expl" put
            // Explain first, looking like any other command.
            let (glyph, tint) = if command.spends_ai() {
                (Glyph::Sparkle, theme::accent())
            } else {
                (Glyph::Prompt, theme::dim())
            };
            rows.push(bar_row(
                glyph::icon(glyph, tint, 15.0),
                command.shown().to_string(),
                None,
                command.keys.clone(),
                selected,
                Message::Nav(NavMsg::PaletteRun(command.title.clone())),
            ));
            continue;
        }
        // Past the files, the symbols the file picker found (Ctrl+P, a
        // question typed: what it found, then the way to ask it).
        if let Some(symbol) = (idx - app.palette.len()).checked_sub(files.len()) {
            rows.push(match app.proj.symbol_index.get(symbol) {
                Some(entry) => symbol_row(entry, selected),
                None => stale_finder_row(selected),
            });
            continue;
        }
        let Some(entry) = files.get(idx - app.palette.len()) else {
            rows.push(stale_finder_row(selected));
            continue;
        };
        let (dir, name) = match entry.rel.rsplit_once('/') {
            Some((d, n)) => (d, n),
            None => ("", entry.rel.as_str()),
        };
        let (shown, dir) = name_and_place(name, dir, FINDER_WORDS_W);
        rows.push(bar_row(
            super::file_icon::file_icon(name, 15.0, theme::dim()),
            crate::highlight::in_order(&shown).into_owned(),
            Some(crate::highlight::in_order(&dir).into_owned()),
            None,
            selected,
            Message::Nav(NavMsg::FinderPick {
                abs: entry.abs.clone(),
                line: None,
                name: None,
            }),
        ));
    }
}

/// The row of a result whose index no longer names an entry (its list was
/// replaced after the finder ranked it): drawn, inert, so row `i` stays the
/// `i`th result — skipping it put the highlight and the scroll-into-view
/// (`reveal_finder_selection`, which places row `i` at `i * FINDER_ROW_H`)
/// one row off for everything after it.
fn stale_finder_row<'a>(selected: bool) -> Element<'a, Message> {
    button(
        container(
            text(tr!("(no longer in the project)"))
                .size(ts::SMALL)
                .color(theme::dim()),
        )
        .height(Fill)
        .align_y(iced::alignment::Vertical::Center),
    )
    .style(theme::finder_row(selected))
    .width(Fill)
    .height(Length::Fixed(FINDER_ROW_H - FINDER_ROW_GAP))
    .padding([0, 10])
    .into()
}

pub(crate) fn finder_file_rows<'a>(app: &'a App, rows: &mut Vec<Element<'a, Message>>) {
    let Some(project) = &app.proj.project else {
        return;
    };
    for (pos, &idx) in app.proj.finder.results.iter().enumerate() {
        let selected = pos == app.proj.finder.selected;
        // Past the files, the symbols the query named.
        if let Some(symbol) = idx.checked_sub(project.files.len()) {
            rows.push(match app.proj.symbol_index.get(symbol) {
                Some(entry) => symbol_row(entry, selected),
                None => stale_finder_row(selected),
            });
            continue;
        }
        let Some(entry) = project.files.get(idx) else {
            rows.push(stale_finder_row(selected));
            continue;
        };
        let (dir, name) = match entry.rel.rsplit_once('/') {
            Some((d, n)) => (d, n),
            None => ("", entry.rel.as_str()),
        };
        // Its folder in what the row has left beside its name, cut at the
        // start: the end of a path says where it is.
        let (shown, dir) = name_and_place(name, dir, FINDER_WORDS_W - FILE_ROW_GAP);
        rows.push(finder_row(
            row![
                super::file_icon::file_icon(name, FILE_ICON_W, theme::dim()),
                // In the order they are spelled (`highlight::in_order`).
                text(crate::highlight::in_order(&shown).into_owned())
                    .size(ts::READING)
                    .wrapping(Wrapping::None),
                space().width(Fill),
                text(crate::highlight::in_order(&dir).into_owned())
                    .size(ts::SMALL)
                    .color(theme::dim())
                    .wrapping(Wrapping::None),
            ]
            .spacing(FILE_ROW_GAP)
            .align_y(iced::Center),
            pos == app.proj.finder.selected,
            entry.rel.clone(),
            Message::Nav(NavMsg::FinderPick {
                abs: entry.abs.clone(),
                line: None,
                name: None,
            }),
        ));
    }
}

/// The palette's commands, each with its key on the right.
pub(crate) fn finder_command_rows<'a>(app: &'a App, rows: &mut Vec<Element<'a, Message>>) {
    for (pos, &idx) in app.proj.finder.results.iter().enumerate() {
        let Some(command) = app.palette.get(idx) else {
            rows.push(stale_finder_row(pos == app.proj.finder.selected));
            continue;
        };
        let keys: Element<'_, Message> = match &command.keys {
            Some(keys) => super::toolbar::row_keycap(keys.clone()),
            None => slot(),
        };
        // What spends an AI call carries the sparkle here as in the
        // command bar: ">" listed Explain and Explain All as plain commands.
        let title: Element<'_, Message> = if command.spends_ai() {
            super::toolbar::ai_words(command.shown(), ts::READING, theme::fg())
        } else {
            text(command.shown().to_string()).size(ts::READING).into()
        };
        rows.push(finder_row(
            row![title, space().width(Fill), keys,]
                .spacing(10)
                .align_y(iced::Center),
            pos == app.proj.finder.selected,
            command.shown().to_string(),
            Message::Nav(NavMsg::PaletteRun(command.title.clone())),
        ));
    }
}

pub(crate) fn finder_symbol_rows<'a>(app: &'a App, rows: &mut Vec<Element<'a, Message>>) {
    for (pos, &idx) in app.proj.finder.results.iter().enumerate() {
        let selected = pos == app.proj.finder.selected;
        rows.push(match app.proj.symbol_index.get(idx) {
            Some(entry) => symbol_row(entry, selected),
            None => stale_finder_row(selected),
        });
    }
}

/// A symbol in the finder and the command bar: laid out as a file's row
/// is — the symbols' braces where a file's icon is, its name where a
/// file's is, its kind after it, and where it is at the row's end. Its
/// kind's column of its own set its name 24 past the files' names, and its
/// place ran on after the name where a file's folder and the command
/// bar's own symbols' places end at the row's end.
fn symbol_row<'a>(entry: &'a crate::index::SymbolEntry, selected: bool) -> Element<'a, Message> {
    // Its name and where it is, in what the row has left beside its icon
    // and its kind.
    let kind = short_kind(&entry.kind);
    let kind_w = super::steady::width_of(kind, ts::CAPTION, crate::fonts::UI);
    let (name, place) = name_and_place(
        &entry.shown_name(),
        &format!("{}:{}", entry.rel, entry.line),
        FINDER_WORDS_W - SYMBOL_TAG_GAP - kind_w,
    );
    finder_row(
        bar_line(
            glyph::icon(Glyph::Braces, theme::dim(), FILE_ICON_W),
            text(crate::highlight::in_order(&name).into_owned())
                .size(ts::READING)
                .wrapping(Wrapping::None)
                .into(),
            Some(
                text(kind)
                    .size(ts::CAPTION)
                    .color(theme::kind_color(&entry.kind))
                    .wrapping(Wrapping::None)
                    .into(),
            ),
            Some(
                text(crate::highlight::in_order(&place).into_owned())
                    .size(ts::SMALL)
                    .color(theme::dim())
                    .wrapping(Wrapping::None)
                    .into(),
            ),
            None,
        ),
        selected,
        entry.name.clone(),
        Message::Nav(NavMsg::FinderPick {
            abs: entry.abs.clone(),
            line: Some(entry.line),
            name: Some(entry.name.clone()),
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::LangStat;

    fn lang(name: &str, code: usize) -> LangStat {
        LangStat {
            name: name.into(),
            files: 1,
            code,
            comments: 0,
            blanks: 0,
        }
    }

    // Regression: the language proportion bar must never let its FillPortion
    // factors sum past u16::MAX — a `Row` sums them into a u16, which panicked the
    // flex layout in debug (the riverpod Stats crash) when several languages were
    // large. Scaling by the total keeps the sum ~BUDGET regardless.
    #[test]
    fn bar_portions_sum_fits_u16_with_multiple_huge_languages() {
        let langs = vec![
            lang("Dart", 500_000),
            lang("TypeScript", 400_000),
            lang("YAML", 5_000),
            lang("Markdown", 0), // zero-code language still gets a sliver, not dropped
        ];
        let portions = bar_portions(&langs);
        assert_eq!(portions.len(), langs.len());
        let sum: u32 = portions.iter().map(|&p| p as u32).sum();
        assert!(
            sum <= u16::MAX as u32,
            "FillPortion sum must fit u16, got {sum}"
        );
        assert!(
            portions.iter().all(|&p| p >= 1),
            "every segment gets at least a 1-wide sliver"
        );
    }

    #[test]
    fn bar_portions_empty_when_no_code() {
        assert!(bar_portions(&[lang("Text", 0)]).is_empty());
    }
}
