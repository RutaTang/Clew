//! The sheet setting what a run is given ([`crate::app::runchoice`]): its
//! arguments, the folder it runs in, its environment — and, for a
//! configuration added beside a row of Run's menu, its name. A test's has
//! no folder: it runs where its tool runs it.

use super::*;

use iced::widget::column;

use crate::app::runchoice::{EditOf, RunEdit, RunField};

/// A sheet's button's padding, as the Setup, tour and fake run sheets set
/// theirs.
const SHEET_BUTTON_PAD: [u16; 2] = [6, 16];

fn name_typed(value: String) -> Message {
    Message::Debug(DebugMsg::ConfigField(RunField::Name, value))
}

fn args_typed(value: String) -> Message {
    Message::Debug(DebugMsg::ConfigField(RunField::Args, value))
}

fn cwd_typed(value: String) -> Message {
    Message::Debug(DebugMsg::ConfigField(RunField::Cwd, value))
}

fn env_typed(value: String) -> Message {
    Message::Debug(DebugMsg::ConfigField(RunField::Env, value))
}

/// The sheet: a field for each thing given, each under its name, and Save
/// — which Enter in any of them presses. A configuration of the reader's
/// has its name first, and Remove at the left of the sheet's foot.
pub(crate) fn run_config_sheet<'a>(edit: &'a RunEdit) -> Element<'a, Message> {
    let save = Message::Debug(DebugMsg::ConfigSave);
    let cancel = Message::Debug(DebugMsg::ConfigCancel);
    // Over its field, as every stacked label is: small and muted. What is
    // typed is the program's — a command line's words — in the code's
    // face; a configuration's name is the reader's own.
    let field = |label: &'static str,
                 hint: &str,
                 value: &'a str,
                 which: RunField,
                 on_input: fn(String) -> Message,
                 code: bool| {
        super::heard::field(value, on_input);
        let mut input = text_input(hint, value)
            .style(theme::input)
            .id(crate::ui::run_edit_input_id(which))
            .on_input(on_input)
            .on_submit(save.clone())
            .size(ts::BASE)
            .padding(6);
        if code {
            input = input.font(crate::fonts::CODE);
        }
        // Its line as tall as the fake run sheet's, which has an ⓘ on it:
        // the two sheets' fields at one pitch.
        let named: Element<'a, Message> = column![
            container(text(label).size(ts::SMALL).color(theme::fg_muted()))
                .height(super::chrome::SHEET_LABEL_H)
                .align_y(iced::Center),
            super::jump::field_named(input, label),
        ]
        .spacing(super::chrome::SHEET_LABEL_GAP)
        .into();
        named
    };
    let own = matches!(edit.of, EditOf::Own);
    // An empty field shows what leaving it empty means, or nothing: a
    // made-up value in it ("examples/data", in a project with both
    // folders) read as one already set. The environment's alone shows how
    // it is written, in words no project's variables are.
    let mut fields: Vec<Element<'a, Message>> = Vec::new();
    if !own {
        // Left empty, it goes by what it runs.
        fields.push(field(
            tr!("Name"),
            &edit.label,
            &edit.name,
            RunField::Name,
            name_typed,
            false,
        ));
    }
    fields.push(field(
        tr!("Arguments"),
        "",
        &edit.given.args,
        RunField::Args,
        args_typed,
        true,
    ));
    if edit.target.takes_folder() {
        fields.push(field(
            tr!("Working Folder"),
            "",
            &edit.given.cwd,
            RunField::Cwd,
            cwd_typed,
            true,
        ));
    }
    fields.push(field(
        tr!("Environment"),
        "NAME=value OTHER=value",
        &edit.given.env,
        RunField::Env,
        env_typed,
        true,
    ));
    // Its title one phrase, in one face, its × at the end of it: what it
    // runs named in it. The name set after the title in the code's face
    // ("New Configuration  shop") read as two things side by side. A long
    // name is cut with an ellipsis at the room the × leaves, as the fake
    // run sheet's is.
    let heading = match edit.of {
        EditOf::New => tr!("New Configuration for {name}", name = edit.label),
        EditOf::Own | EditOf::Config(_) => tr!("Configuration for {name}", name = edit.label),
    };
    const TITLE_GAP: f32 = 8.0;
    let title_w = super::chrome::DIALOG_W
        - 2.0 * super::chrome::CONFIRM_PAD
        - super::chrome::CLOSE_SIDE
        - TITLE_GAP
        - 2.0;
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
    // A configuration kept can be taken away where it is set, as a
    // breakpoint is where its condition is.
    let remove = matches!(edit.of, EditOf::Config(_)).then(|| {
        super::chrome::sheet_remove(
            tr!("Remove"),
            Message::Debug(DebugMsg::ConfigRemove),
            ts::BASE,
            SHEET_BUTTON_PAD,
        )
    });
    let cancel_b = button(text(tr!("Cancel")).size(ts::BASE))
        .style(theme::toolbar_button)
        .padding(SHEET_BUTTON_PAD)
        .on_press(super::heard::answer(
            tr!("Cancel"),
            super::heard::Answer::No,
            cancel.clone(),
        ));
    let save_b = button(text(tr!("Save")).size(ts::BASE).color(theme::on_accent()))
        .style(theme::primary_button)
        .padding(SHEET_BUTTON_PAD)
        .on_press(super::heard::answer(
            tr!("Save"),
            super::heard::Answer::Yes,
            save,
        ));
    let filled = column![
        title,
        Column::with_children(fields).spacing(super::chrome::SHEET_FIELD_GAP)
    ]
    .spacing(14);
    let foot = Row::new()
        .push(remove)
        .push(space().width(Fill))
        .push(cancel_b)
        .push(save_b)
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
