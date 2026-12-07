//! Fake run's inputs sheet and the fake debug panel (see `app::fakerun`).

use super::*;
// Explicit macro imports shadow the glob from `super`, disambiguating
// iced's column!/row! from the prelude macros of the same name.
use iced::widget::{column, row};

use crate::app::fakerun::{Sheet, Sim, field_id};
use crate::fakerun::Field;
use crate::{FakeMsg, SimCmd};

/// What typing into the sheet's `i`th field sends, as a plain function so
/// voice can type into it too (`heard::field`); the sheet has at most this
/// many fields that can be typed into by voice — the rest by hand only.
const FIELD_INPUT: [fn(String) -> Message; 8] = [
    |v| Message::Fake(FakeMsg::Field(0, v)),
    |v| Message::Fake(FakeMsg::Field(1, v)),
    |v| Message::Fake(FakeMsg::Field(2, v)),
    |v| Message::Fake(FakeMsg::Field(3, v)),
    |v| Message::Fake(FakeMsg::Field(4, v)),
    |v| Message::Fake(FakeMsg::Field(5, v)),
    |v| Message::Fake(FakeMsg::Field(6, v)),
    |v| Message::Fake(FakeMsg::Field(7, v)),
];

/// What a field of the sheet says: the label over it, the hint in it
/// while it is empty, and what it takes — and what leaving it empty does —
/// behind the ⓘ at the end of its label's line.
pub(crate) struct FieldWords {
    pub(crate) label: String,
    pub(crate) hint: String,
    pub(crate) info: String,
}

/// [`FieldWords`] for `field`. As few of them on the sheet as say what the
/// field is: a parameter's hint is its default and no more, and a sentence
/// on what a field takes is behind its ⓘ — as hints and as lines under the
/// fields, the sheet was more of Clew's words than of the reader's.
pub(crate) fn field_words(field: &Field) -> FieldWords {
    let (label, hint, info) = match field {
        // A parameter's type is not in its hint: it stands after its name
        // ([`fake_sheet`]), where the first letter typed does not take it
        // away. Its default is what an empty field leaves it, so it is
        // what the empty field shows.
        Field::Param { name, default, .. } if default.is_empty() => (
            name.clone(),
            String::new(),
            tr!(
                "A value, or a description in words. If you leave this empty, Clew assumes a typical {name} and shows it in the run.",
                name = name
            ),
        ),
        Field::Param { name, default, .. } => (
            name.clone(),
            default.clone(),
            tr!(
                "A value, or a description in words. If you leave this empty, it keeps its default, {default}.",
                default = default
            ),
        ),
        Field::Inputs => (
            tr!("Inputs").to_string(),
            tr!("e.g. 2, 3").to_string(),
            tr!(
                "What it is called with: values, or a description in words. If you leave this empty, Clew assumes typical inputs and shows them in the run."
            )
            .to_string(),
        ),
        Field::Construct => (
            tr!("Create It With").to_string(),
            tr!("e.g. Cart(items=[])").to_string(),
            tr!(
                "How it is made: a call, or a description in words. If you leave this empty, Clew makes a typical one and shows it in the run."
            )
            .to_string(),
        ),
        Field::Calls => (
            tr!("Then Call").to_string(),
            tr!("e.g. add(\"tea\", 2); total()").to_string(),
            tr!(
                "What is called on it, in order. If you leave this empty, Clew picks typical calls and shows them in the run."
            )
            .to_string(),
        ),
        // A name over it, as every other field has: "Anything else it
        // depends on (optional)" was a sentence. "Extra" says it may be
        // left out; plain "Context" is a kind of store's name in the
        // catalogs, kept in English there.
        Field::Context => (
            tr!("Extra Context").to_string(),
            String::new(),
            tr!(
                "Anything else it depends on: a file's contents, what a service returns, the time. If you leave this empty, Clew assumes what is typical and shows it in the run."
            )
            .to_string(),
        ),
    };
    FieldWords { label, hint, info }
}

/// A sheet's button's padding, as the Setup and tour sheets set theirs.
const SHEET_BUTTON_PAD: [u16; 2] = [6, 16];
/// The most room a parameter's type takes after its name, a longer one cut
/// with an ellipsis: the ⓘ at the line's end keeps its place.
const TYPE_W: f32 = 320.0;
/// The room kept for the link after the reason a suggestion failed, which
/// would else take the whole line and leave the link none.
const FIX_ROOM: f32 = 110.0;

/// The inputs sheet: a field per parameter (or how a type is made and
/// used), what else the code depends on, and Run. Everything in it starts
/// on the fields' left edge and ends on their right one.
pub(crate) fn fake_sheet<'a>(sheet: &'a Sheet) -> Element<'a, Message> {
    let run = Message::Fake(FakeMsg::Run);
    let cancel = Message::Fake(FakeMsg::CloseSheet);
    let inner = super::chrome::DIALOG_W - 2.0 * super::chrome::CONFIRM_PAD;
    let mut fields: Vec<Element<'a, Message>> = Vec::new();
    for (i, (field, value)) in sheet.fields.iter().zip(&sheet.values).enumerate() {
        let FieldWords { label, hint, info } = field_words(field);
        let named = label.clone();
        // Over its field, as every stacked label is: small and muted, the
        // field what is read. A parameter by its name in the code's face,
        // its type after it, dimmer: there while the field is typed in —
        // as the field's hint it went with the first letter.
        let mut over = Row::new()
            .spacing(8)
            .height(super::chrome::SHEET_LABEL_H)
            .align_y(iced::Center);
        match field {
            Field::Param { hint: of, .. } => {
                over = over.push(
                    text(label)
                        .size(ts::SMALL)
                        .font(crate::fonts::CODE)
                        .color(theme::fg_muted())
                        .wrapping(Wrapping::None),
                );
                if !of.is_empty() {
                    over = over.push(
                        text(super::archview::fit(
                            of,
                            ts::SMALL,
                            crate::fonts::CODE,
                            TYPE_W,
                        ))
                        .size(ts::SMALL)
                        .font(crate::fonts::CODE)
                        .color(theme::dim())
                        .wrapping(Wrapping::None),
                    );
                }
            }
            _ => over = over.push(text(label).size(ts::SMALL).color(theme::fg_muted())),
        }
        // What the field takes, and what leaving it empty does, behind an
        // ⓘ, as Settings says what a field is for — every field's, at the
        // end of its label's line, in a box as wide as the title's ×, so
        // each stands under it. As a line under a field it was read once
        // and then in the way, and went with the first letter typed, the
        // sheet moving under the pointer; after the name, each stood where
        // its own name ended, no two under one another.
        over = over
            .push(space().width(Fill))
            .push(container(super::toolbar::info_tip(info)).center_x(super::chrome::CLOSE_SIDE));
        let mut input = text_input(&hint, value)
            .style(theme::input)
            .id(field_id(i))
            .on_submit(run.clone())
            .size(ts::BASE)
            .padding(6);
        match FIELD_INPUT.get(i) {
            Some(&on_input) => {
                super::heard::field(value, on_input);
                input = input.on_input(on_input);
            }
            None => input = input.on_input(move |v| Message::Fake(FakeMsg::Field(i, v))),
        }
        if matches!(field, Field::Param { .. }) {
            input = input.font(crate::fonts::CODE);
        }
        let input = super::jump::field_named(input, &named);
        fields.push(
            column![over, input]
                .spacing(super::chrome::SHEET_LABEL_GAP)
                .into(),
        );
    }
    // With no inputs to give it — no parameters, no list of inputs — what
    // is suggested is its context, named as the field it fills is:
    // "Suggest Inputs" offered what it could not have. How a type is made
    // and what is called on it are its inputs, and are suggested too.
    let has_inputs = sheet.fields.iter().any(|f| !matches!(f, Field::Context));
    let (suggest_name, suggest_tip) = if has_inputs {
        (
            tr!("Suggest Inputs"),
            tr!("Suggest Inputs with AI (One AI Call)"),
        )
    } else {
        (
            tr!("Suggest Context"),
            tr!("Suggest Context with AI (One AI Call)"),
        )
    };
    let suggest_label = if sheet.suggesting.is_some() {
        tr!("Suggesting…")
    } else {
        suggest_name
    };
    // Both ask the AI: marked so, each with what it costs where the
    // pointer rests. Every button of the sheet at the size and height the
    // other sheets' are (Setup's, the tour's). Suggest at the left of the
    // foot as a sheet's Remove is (`chrome::sheet_remove`): the fields'
    // bordered well, its edge on their edge. As bare words with a button's
    // padding and no shape, it began a step in from everything over it and
    // read as shifted right.
    let suggest = super::toolbar::tip_at(
        button(super::toolbar::ai_words(
            suggest_label,
            ts::BASE,
            if sheet.suggesting.is_some() {
                theme::dim()
            } else {
                theme::fg()
            },
        ))
        .style(theme::secondary_button)
        .padding(SHEET_BUTTON_PAD)
        .on_press_maybe(
            sheet
                .suggesting
                .is_none()
                .then(|| super::heard::said(suggest_name, Message::Fake(FakeMsg::Suggest))),
        ),
        suggest_tip,
        None,
        iced::widget::tooltip::Position::Top,
    );
    let cancel_b = button(text(tr!("Cancel")).size(ts::BASE))
        .style(theme::toolbar_button)
        .padding(SHEET_BUTTON_PAD)
        .on_press(super::heard::answer(
            tr!("Cancel"),
            super::heard::Answer::No,
            cancel.clone(),
        ));
    // Fake Debug steps through what Fake Run lands at the end of: the
    // sheet says which it is, and its button does that.
    let (heading, go) = if sheet.debug {
        (
            tr!("Fake Debug {name}", name = sheet.target.name),
            tr!("Debug"),
        )
    } else {
        (tr!("Fake Run {name}", name = sheet.target.name), tr!("Run"))
    };
    let run_b = super::toolbar::tip_at(
        button(super::toolbar::ai_words(go, ts::BASE, theme::on_accent()))
            .style(theme::primary_button)
            .padding(SHEET_BUTTON_PAD)
            .on_press(super::heard::answer(
                go,
                super::heard::Answer::Yes,
                run.clone(),
            )),
        tr!(
            "Work out what it does with AI, without running it (a few AI calls, since it first reads the code it calls)"
        ),
        None,
        iced::widget::tooltip::Position::Top,
    );
    // Its title one phrase, in one face, its × at the end of it, as a run
    // configuration's is: "Fake Run" and then the name in the code's face
    // were two sizes of letter on one line, and a long name ran on past
    // the sheet's edge, the × with it. Cut with an ellipsis at the room
    // the × leaves.
    const TITLE_GAP: f32 = 8.0;
    let title_w = inner - super::chrome::CLOSE_SIDE - TITLE_GAP - 2.0;
    let title = Row::new()
        .push(
            container(
                text(super::archview::fit(
                    &heading,
                    ts::TITLE,
                    crate::fonts::UI,
                    title_w,
                ))
                .size(ts::TITLE)
                .color(theme::fg())
                .wrapping(Wrapping::None),
            )
            .width(Fill),
        )
        .push(super::chrome::close_button(cancel.clone()))
        .spacing(TITLE_GAP)
        .align_y(iced::Center);
    // Why no inputs came, and the way to the setting it points at right
    // after it: at the line's far end, the link's own padding set its word
    // a step in from the fields' edge. Suggest inputs, under it, asks
    // again.
    let failed = sheet.suggest_failed.as_ref().map(|why| {
        let fix = crate::app::tasks::setting_to_fix(why).map(super::panes::settings_fix_button);
        let room = if fix.is_some() {
            inner - FIX_ROOM
        } else {
            inner
        };
        let line: Element<'_, Message> = Row::new()
            .push(
                container(
                    text(tr!(
                        "No inputs suggested: {why}",
                        why = crate::app::tasks::ai_reason(why)
                    ))
                    .size(ts::SMALL)
                    .color(theme::danger())
                    .wrapping(Wrapping::WordOrGlyph),
                )
                .max_width(room),
            )
            .push(fix)
            .spacing(2)
            .align_y(iced::Center)
            .into();
        line
    });
    // Framed and placed as the other sheets are: centred, at their width
    // and padding. Pinned near the top in a prompt's frame, it was a
    // narrower sheet of its own.
    let filled = Column::new()
        .push(title)
        .push(Column::with_children(fields).spacing(super::chrome::SHEET_FIELD_GAP))
        .push(failed)
        .spacing(14);
    let foot = Row::new()
        .push(suggest)
        .push(space().width(Fill))
        .push(cancel_b)
        .push(run_b)
        .spacing(10)
        .align_y(iced::Center);
    let panel = container(
        Column::new()
            .push(filled)
            .push(foot)
            .spacing(super::chrome::SHEET_FOOT_GAP),
    )
    .width(super::chrome::DIALOG_W)
    .padding(super::chrome::CONFIRM_PAD)
    .style(theme::modal_panel);
    modal(panel, Placement::Center, Backdrop::Dim(Some(cancel)))
}

/// A header's control in words: what it says, what it does, and whether it
/// can now. At the small size the debug header's Walk this run is set in,
/// as the words beside them are.
pub(crate) fn control<'a>(
    label: &'static str,
    msg: Message,
    enabled: bool,
) -> Element<'a, Message> {
    let mut b = button(text(label).size(ts::SMALL).wrapping(Wrapping::None))
        .style(theme::toolbar_button)
        .padding([2, 8]);
    if enabled {
        b = b.on_press(super::heard::said(label, msg));
    }
    b.into()
}

/// The hairline between a header's words and its stepping controls, as the
/// real debugger's header has it.
pub(crate) fn rule<'a>() -> Element<'a, Message> {
    container(space().width(1).height(16))
        .style(|_: &iced::Theme| iced::widget::container::Style {
            background: Some(theme::hairline().into()),
            ..Default::default()
        })
        .into()
}

/// A column's heading, in the style of every panel's section headings.
pub(crate) fn heading<'a>(words: &'a str) -> Element<'a, Message> {
    super::explain_view::section_label(words)
}

/// The bottom panel's fake debug session: the run being worked out, why
/// it brought no trace, or the trace stepped through — its stack, its
/// values (what the line changed marked), and what the model says of it.
pub(crate) fn fake_panel(app: &App) -> Element<'_, Message> {
    let fake = &app.proj.fake;
    // Which it was asked as: the run being worked out's, else the trace's,
    // else the last sheet's.
    let debug = fake
        .working
        .as_ref()
        .map(|w| w.debug)
        .or(fake.sim.as_ref().map(|s| s.debug))
        .or(fake.last.as_ref().map(|s| s.debug))
        .unwrap_or(true);
    // What is run and how it stands; with no `status`, being worked out —
    // the mark of work under way where its state will be said ("working it
    // out…" stood there).
    let lead = |name: &str, status: Option<String>| {
        let said: Element<'_, Message> = match status {
            Some(status) => text(status)
                .size(ts::SMALL)
                .color(theme::dim())
                .wrapping(Wrapping::None)
                .into(),
            None => super::meter::working(),
        };
        row![
            text(if debug {
                tr!("Fake Debug")
            } else {
                tr!("Fake Run")
            })
            .size(ts::BASE)
            .color(theme::fg())
            .wrapping(Wrapping::None),
            text(name.to_string())
                .size(ts::SMALL)
                .font(crate::fonts::CODE)
                .color(theme::accent())
                .wrapping(Wrapping::None),
            said,
        ]
        .spacing(8)
        .align_y(iced::Center)
    };
    // No Close of its own: its run's tab has the × that closes it.
    let edit = || control(tr!("Edit Inputs"), Message::Fake(FakeMsg::EditInputs), true);

    let (header, body): (Element<'_, Message>, Element<'_, Message>) =
        if let Some(w) = fake.working.as_ref() {
            let header = row![
                container(lead(&w.target.name, None)).width(Fill).clip(true),
                super::panels::step_control(
                    Glyph::Stop,
                    tr!("Stop"),
                    None,
                    Message::Fake(FakeMsg::Stop),
                    None
                ),
            ]
            .spacing(8)
            .align_y(iced::Center);
            let mut rows: Vec<Element<'_, Message>> = Vec::new();
            for read in &w.reading {
                rows.push(
                    text(read.clone())
                        .size(ts::SMALL)
                        .color(theme::dim())
                        .wrapping(Wrapping::None)
                        .into(),
                );
            }
            (header.into(), debug_col(rows))
        } else if let Some(why) = fake.failed.as_ref() {
            let name = fake.last.as_ref().map_or("", |s| s.target.name.as_str());
            let mut header = row![
                container(lead(name, Some(tr!("failed").to_string())))
                    .width(Fill)
                    .clip(true),
                // Its inputs first, to change or run as they were: asked,
                // so said with "…".
                control(tr!("Try Again…"), Message::Fake(FakeMsg::EditInputs), true),
            ]
            .spacing(4)
            .align_y(iced::Center);
            // Where it points at a setting (the base URL, the key), the
            // way there: it said "in Settings" with only Try again and
            // Close beside it. The Settings every failure has, as the
            // fake run's sheet has it.
            if let Some(field) = crate::app::tasks::setting_to_fix(why) {
                header = header.push(super::panes::settings_fix_button(field));
            }
            let rows = vec![
                text(crate::app::fakerun::fake_failed(
                    fake.last.as_ref().is_some_and(|s| s.debug),
                    why,
                ))
                .size(ts::SMALL)
                .color(theme::danger())
                .into(),
            ];
            (header.into(), debug_col(rows))
        } else if let Some(sim) = fake.sim.as_ref() {
            let total = sim.trace.steps.len();
            let status = if sim.ended {
                tr!("finished").to_string()
            } else {
                tr!("step {n} of {total}", n = sim.at + 1, total = total).to_string()
            };
            let live = !sim.ended;
            // The real debugger's controls, drawn as it draws them and in
            // its order — then what only a worked-out run can do: a step
            // back, and back to its start.
            let ended = (!live).then_some(tr!("The run has ended"));
            let step = |glyph, name, cmd, why_not| {
                super::panels::step_control(
                    glyph,
                    name,
                    None,
                    Message::Fake(FakeMsg::Step(cmd)),
                    why_not,
                )
            };
            let steps = row![
                step(Glyph::Continue, tr!("Continue"), SimCmd::Continue, ended),
                step(Glyph::StepOver, tr!("Step Over"), SimCmd::Over, ended),
                step(Glyph::StepInto, tr!("Step Into"), SimCmd::Into, ended),
                step(Glyph::StepOut, tr!("Step Out"), SimCmd::Out, ended),
                step(
                    Glyph::StepBack,
                    tr!("Step Back"),
                    SimCmd::Back,
                    (!sim.ended && sim.at == 0).then_some(tr!("This is the first step")),
                ),
                step(Glyph::Restart, tr!("Start Over"), SimCmd::Restart, None),
            ]
            .spacing(super::panels::CONTROL_GAP)
            .align_y(iced::Center);
            let controls = row![
                control(tr!("Ask Why"), Message::Fake(FakeMsg::AskWhy), live),
                edit(),
            ]
            .spacing(4)
            .align_y(iced::Center);
            let header = row![
                container(lead(&sim.target.name, Some(status)))
                    .width(Fill)
                    .clip(true),
                controls,
                rule(),
                steps,
            ]
            .spacing(8)
            .align_y(iced::Center);
            (header.into(), sim_columns(sim))
        } else {
            (space().into(), space().into())
        };
    container(column![header, body].spacing(6).padding([8, 12]))
        .width(Fill)
        .height(Fill)
        .style(theme::on_sheet)
        .into()
}

/// The trace's columns: the stack, the values, and the notes.
fn sim_columns(sim: &Sim) -> Element<'_, Message> {
    let trace = &sim.trace;
    let step = trace.steps.get(sim.at);

    // The stack: each frame's line, innermost first; a click goes there.
    let mut stack: Vec<Element<'_, Message>> = vec![super::panels::stack_heading()];
    for at in trace.stack(sim.at) {
        let s = &trace.steps[at];
        let name = if s.function.is_empty() {
            sim.target.name.clone()
        } else {
            s.function.clone()
        };
        stack.push(
            button(
                column![
                    text(name.clone())
                        .size(ts::SMALL)
                        .color(theme::accent())
                        .wrapping(Wrapping::None),
                    text(format!("{}:{}", s.file, s.line))
                        .size(ts::CAPTION)
                        .color(theme::dim())
                        .wrapping(Wrapping::None),
                ]
                .spacing(0),
            )
            .style(theme::list_row(at == sim.at))
            .width(Fill)
            .padding([
                super::panels::STACK_ROW_PAD_Y,
                super::panels::STACK_ROW_PAD_X,
            ])
            .on_press(super::heard::said(&name, Message::Fake(FakeMsg::Goto(at))))
            .into(),
        );
    }

    // The values once the line has run; what it changed in the warning
    // colour.
    let mut vars: Vec<Element<'_, Message>> = vec![heading(tr!("VARIABLES"))];
    if let Some(step) = step {
        let changed = trace.changed(sim.at);
        for (name, value) in &step.vars {
            let color = if changed.contains(name.as_str()) {
                theme::warning()
            } else {
                theme::fg()
            };
            vars.push(
                row![
                    text(name.clone())
                        .size(ts::SMALL)
                        .font(crate::fonts::CODE)
                        .color(theme::accent())
                        .wrapping(Wrapping::None),
                    text(" = ").size(ts::SMALL).color(theme::dim()),
                    text(value.clone())
                        .size(ts::SMALL)
                        .font(crate::fonts::CODE)
                        .color(color)
                        .wrapping(Wrapping::None),
                ]
                .into(),
            );
        }
    }

    // What the model says of the line, and of the whole run.
    let mut notes: Vec<Element<'_, Message>> = Vec::new();
    if !sim.ended
        && let Some(step) = step
    {
        notes.push(heading(tr!("THIS LINE")));
        if !step.note.is_empty() {
            notes.push(
                text(step.note.clone())
                    .size(ts::SMALL)
                    .color(theme::fg())
                    .into(),
            );
        }
    }
    notes.push(heading(tr!("RETURNS")));
    notes.push(
        text(if trace.returns.is_empty() {
            "—".to_string()
        } else {
            trace.returns.clone()
        })
        .size(ts::SMALL)
        .font(crate::fonts::CODE)
        .color(if sim.ended {
            theme::success()
        } else {
            theme::fg()
        })
        .into(),
    );
    if !trace.output.is_empty() {
        notes.push(heading(tr!("OUTPUT")));
        for line in &trace.output {
            notes.push(
                text(line.clone())
                    .size(ts::SMALL)
                    .font(crate::fonts::CODE)
                    .color(theme::fg())
                    .wrapping(Wrapping::None)
                    .into(),
            );
        }
    }
    if !trace.assumptions.is_empty() {
        notes.push(heading(tr!("ASSUMED")));
        for a in &trace.assumptions {
            notes.push(
                text(format!("• {a}"))
                    .size(ts::SMALL)
                    .color(theme::dim())
                    .into(),
            );
        }
    }
    if trace.cut {
        notes.push(
            text(trn!(
                "Cut short at 1 step",
                "Cut short at {n} steps",
                trace.steps.len()
            ))
            .size(ts::CAPTION)
            .color(theme::warning())
            .into(),
        );
    }
    row![debug_col(stack), debug_col(vars), debug_col(notes)]
        .spacing(6)
        .height(Fill)
        .into()
}
