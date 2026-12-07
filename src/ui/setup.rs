//! The setup sheet (see `crate::app::setup`): a first open's question —
//! where clew keeps its data, its language servers, explaining it — and
//! "Set Up Project" and Explain All asking again.

use iced::widget::{checkbox, column, container, row, space, text};

use super::button;
use iced::{Element, Fill, Padding};

use super::chrome::{Backdrop, CONFIRM_PAD, DIALOG_W, Placement, modal};
use super::ts;
use crate::app::message::{Message, ProjectMsg};
use crate::app::setup::{ProjectSetup, SetupMode, SetupServer, explain_line, servers_listed};
use crate::app::state::App;
use crate::theme;
use crate::{tr, tr_noop, trn};

/// Room under a tick for what it takes, lined up with its label: the box
/// and the gap after it.
const DETAIL_INDENT: f32 = super::form::CHECK + super::form::CHECK_GAP;

/// The height of an ⓘ (`toolbar::info_tip`): its 13 px mark in 2 px of
/// padding. The line a figure's label is set in, with one or without.
const INFO_H: f32 = 17.0;
/// Between a figure and its label.
const FIGURE_GAP: f32 = 2.0;
/// The bar that keeps a figure's place while the project is counted.
const FIGURE_WAIT: iced::Size = iced::Size::new(44.0, 12.0);
/// The bar that keeps a tick's line while the project is looked at.
const LINE_WAIT: iced::Size = iced::Size::new(72.0, 8.0);

/// The sheet's language-servers row, as `(ticked, changeable, line)`, or
/// none: its line each server on a line of its own, and `None` while the
/// project is still looked at — a quiet bar in its place, where "Checking
/// the project…" stood for an instant.
/// Listed once the look is in; the row stands from the first frame,
/// ticked as it will be (they are set up unless the reader says not), and
/// its line keeps its room — on a first open, two lines', which two
/// servers fill — so the look landing neither ticks it nor grows the
/// sheet under Open. ("Set Up"
/// keeps one: its Apply answers no question, and the second stood empty
/// under every "Ready".) Nothing to set up is done, not declined. A
/// project on another machine has nothing to say of them, from the first
/// frame on: its servers ask on its host.
pub(crate) fn servers_row(
    setup: Option<&ProjectSetup>,
    remote: bool,
) -> Option<(bool, bool, Option<String>)> {
    match setup
        .and_then(|s| s.census.as_ref())
        .map(|c| c.servers.as_slice())
    {
        None => Some((true, false, None)),
        // Nothing was looked at from here: no row, on a first open or in
        // "Set Up" — which said "Ready" of servers no one had checked.
        Some([]) if remote => None,
        // A folder with no code: none to read, not all of them ready.
        Some([]) if setup.is_some_and(|s| s.no_code) => Some((
            false,
            false,
            Some(tr!("No code here for them to read.").to_string()),
        )),
        Some([]) => Some((true, false, Some(tr!("Ready").to_string()))),
        // Only servers whose toolchain is not installed: how to get it is
        // said, and there is nothing to tick — ticked, Apply was lit and
        // set nothing up.
        Some(list) if !list.iter().any(SetupServer::settable) => {
            Some((false, false, Some(servers_listed(list))))
        }
        Some(list) => Some((
            setup.is_some_and(|s| s.servers),
            true,
            Some(servers_listed(list)),
        )),
    }
}

/// Why the sheet's main button waits while the project is looked at: said
/// where the pointer rests, and to what is said for it.
const LOOKING: &str = tr_noop!("Ready once the project is checked");
/// Why Apply or Explain has nothing to do, told to what is said for it.
/// Not written on the sheet: beside a faded Apply it was the app on itself,
/// under ticks that already show there is nothing to apply.
const NOTHING_SET_UP: &str = tr_noop!("The language servers are already set up.");
const NOTHING_SETTABLE: &str =
    tr_noop!("Nothing can be set up until what is missing is installed.");
const NOTHING_TO_EXPLAIN: &str = tr_noop!("Nothing is left to explain.");
const NO_CODE: &str = tr_noop!("There is no code here to explain.");
const TICK_SOMETHING: &str = tr_noop!("Tick what you want to set up.");

/// The sheet for `root`: `setup` as it stands (a first open's before its
/// look at the project is in may not have one yet). `asked` holds back a
/// first open's Open until it can have been read, as every question's
/// Allow is.
pub(crate) fn setup_sheet<'a>(
    app: &'a App,
    root: &'a std::path::Path,
    setup: Option<&'a ProjectSetup>,
    asked: impl Into<crate::ui::placed::Asked>,
) -> Element<'a, Message> {
    let asked = asked.into();
    let mode = setup.map_or(SetupMode::Open, |s| s.mode);
    let name = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.display().to_string());
    let census = setup.and_then(|s| s.census.as_ref());
    let calls = setup.map(|s| s.census.as_ref().map(|c| c.calls));
    // What those calls are likely to cost, with the count of them: said
    // before anything is spent, not after. The Overview's among them, the
    // one call the pass ends on.
    let counted = calls.flatten().flatten();
    let nodes = census.map_or(0, |c| c.nodes);
    let estimate = counted.and_then(|n| {
        Some((
            crate::app::setup::calls_in_all(n),
            app.explain_estimate(n, nodes)?,
        ))
    });
    // The count, its tokens and its money as three figures on one line.
    // That explaining also builds the search index stood on a line of its
    // own under them: how the app works, not what the reader chooses by.
    let explain_says = match &estimate {
        Some((n, e)) => e.figures(*n),
        // A folder with no code in it says so: "Nothing left to explain"
        // read as if all of it had been explained. The sheet's folder, as
        // its look found it — on a first open, not the project open now.
        None if counted == Some(0) && setup.is_some_and(|s| s.no_code) => {
            crate::i18n::lookup(NO_CODE).to_string()
        }
        None => explain_line(app.llm_available, calls.flatten()),
    };
    // The look at the project still on its way.
    let looking = setup.is_some() && census.is_none();

    // Each asked for by its own name, as its tool on the strip and its
    // row in every menu have it: "Explain {name}?" and "Set Up {name}"
    // were second names for them. A first open names the folder it asks
    // about, which is not open.
    let title = match mode {
        SetupMode::Open => tr!("Open {name}", name = name),
        SetupMode::Manage => tr!("Set Up Project").to_string(),
        SetupMode::Explain => tr!("Explain All").to_string(),
    };
    let title = text(title).size(ts::TITLE).color(theme::fg());
    // A first open's ×, as Escape: the project is not opened — said in its
    // tip, beside Open without setup, which opens it.
    let header: Element<'a, Message> = if mode == SetupMode::Open {
        row![
            title,
            space().width(Fill),
            super::chrome::close_button_saying(
                // "No" to opening it.
                super::heard::answer(
                    tr!("Close Without Opening"),
                    super::heard::Answer::No,
                    Message::Project(ProjectMsg::ConsentDenied(root.to_path_buf())),
                ),
                tr!("Close Without Opening"),
            ),
        ]
        .align_y(iced::Center)
        .into()
    } else {
        // The other sheets' × too, as their Cancel: the first open's had
        // one, "Set up" none, and the same dialog looked two ways.
        row![
            title,
            space().width(Fill),
            super::chrome::close_button_saying(
                Message::Project(ProjectMsg::SetupClose),
                tr!("Close"),
            ),
        ]
        .align_y(iced::Center)
        .into()
    };
    let mut body = column![header].spacing(14);

    if mode == SetupMode::Open {
        body = body.push(
            column![
                row![
                    text(tr!("Project data folder:"))
                        .size(ts::BODY)
                        .color(theme::dim()),
                    // In the folder the sheet is named for, always: its whole
                    // path ran on, wrapped mid-name, where the pointer
                    // finds it now.
                    super::toolbar::tip_wrapped(
                        text(".clew")
                            .size(ts::BODY)
                            .font(crate::fonts::CODE)
                            .color(theme::fg_muted())
                            .wrapping(iced::widget::text::Wrapping::None),
                        format!("{}/.clew", root.display()),
                        iced::widget::tooltip::Position::Bottom,
                    ),
                ]
                .spacing(6)
                .align_y(iced::Center),
                // What of it git sees: its notes showed up among the
                // reader's uncommitted changes with no word why.
                text(tr!(
                    "Its notes and project settings can be committed with the project. Your own reading state stays out of git."
                ))
                .size(ts::SMALL)
                .color(theme::dim())
                .wrapping(iced::widget::text::Wrapping::Word),
            ]
            .spacing(4),
        );
    }

    let choice = |label: &'a str,
                  on: bool,
                  toggle: Option<fn(bool) -> Message>,
                  detail: Option<(Option<String>, f32)>,
                  ai: bool,
                  link: Option<Element<'a, Message>>|
     -> Element<'a, Message> {
        let tick = checkbox(on)
            .style(theme::check)
            .label(label)
            .size(super::form::CHECK)
            .spacing(super::form::CHECK_GAP)
            .text_size(ts::BASE);
        if let Some(toggle) = toggle {
            super::heard::switch(label, on, toggle);
        }
        let mut col = column![
            // A tick is pressed by its jump code and the keyboard's ring as
            // by a click.
            {
                let tick: Element<'a, Message> = match toggle {
                    Some(toggle) => super::jump::mark(tick.on_toggle(toggle), toggle(!on)),
                    None => tick.into(),
                };
                // What spends AI calls is marked so, as everywhere else;
                // faded with a tick that cannot be changed, as a control's
                // mark is with its words — lit, it read as live.
                if ai {
                    let mark = if toggle.is_some() {
                        theme::accent()
                    } else {
                        theme::dim()
                    };
                    row![
                        tick,
                        crate::glyph::icon(crate::glyph::Glyph::Sparkle, mark, 13.0),
                    ]
                    .spacing(6)
                    .align_y(iced::Center)
                    .into()
                } else {
                    tick
                }
            },
        ];
        if let Some((detail, lines)) = detail {
            let line = text::LineHeight::default().to_absolute(ts::SMALL.into()).0;
            let said: Element<'a, Message> = match detail {
                Some(detail) => text(detail).size(ts::SMALL).color(theme::dim()).into(),
                // Still looked for: a quiet bar in its line, as a figure's
                // place is kept on Explain All's sheet. Words for it were
                // read for an instant, and gone.
                None => container(
                    container(space().width(LINE_WAIT.width).height(LINE_WAIT.height))
                        .style(theme::chip),
                )
                .height(line)
                .align_y(iced::Center)
                .into(),
            };
            col = col.push(
                container(row![
                    // The room the line keeps, whatever it says for now: a
                    // pixel wide (a row drops what has no width), taken off
                    // the indent.
                    space().width(1).height(lines * line),
                    said,
                ])
                .padding(Padding {
                    left: DETAIL_INDENT - 1.0,
                    ..Padding::ZERO
                }),
            );
        }
        // What puts the tick right, under it, a button's edge on the
        // label's own.
        let col = match link {
            Some(link) => col.push(container(link).padding(Padding {
                left: DETAIL_INDENT,
                ..Padding::ZERO
            })),
            None => col,
        };
        col.spacing(3).into()
    };

    match mode {
        SetupMode::Open | SetupMode::Manage => {
            if let Some((on, changeable, detail)) = servers_row(setup, app.connection.is_remote()) {
                let toggle = changeable.then_some(
                    (|on| Message::Project(ProjectMsg::SetupServers(on))) as fn(bool) -> Message,
                );
                body = body.push(choice(
                    tr!("Language Servers"),
                    on,
                    toggle,
                    Some((detail, if mode == SetupMode::Open { 2.0 } else { 1.0 })),
                    false,
                    None,
                ));
            }
            let can_explain =
                app.llm_available && !matches!(census.map(|c| c.calls), Some(Some(0)));
            // No key: where one is added, a click away, in the line's place
            // — "Needs an API key in Settings." over a button that says "Add
            // an API key…" said it twice. No estimate can come without one.
            // The same quiet button as the tour's sheet has for it: a link
            // in the accent here and a filled button there read as two
            // things. Not the sheet's primary, which is Open at its foot.
            let add_key: Option<Element<'a, Message>> = (!app.llm_available).then(|| {
                button(text(tr!("Add an API Key…")).size(ts::BODY))
                    .style(theme::secondary_button)
                    .padding([4, 12])
                    .on_press(super::heard::said(
                        tr!("Add an API Key…"),
                        Message::Settings(crate::SettingsMsg::OpenAt(
                            crate::SettingsPage::LanguageModel,
                        )),
                    ))
                    .into()
            });
            // By the name it has everywhere: "Explain the Project" was a
            // second one for Explain All. What it takes still counted: a
            // quiet bar in the line's place.
            let counted_yet = calls.flatten().is_some();
            body = body.push(choice(
                tr!("Explain All"),
                setup.is_some_and(|s| s.explain),
                can_explain.then_some(|on| Message::Project(ProjectMsg::SetupExplain(on))),
                app.llm_available
                    .then_some((counted_yet.then_some(explain_says), 1.0)),
                true,
                add_key,
            ));
        }
        SetupMode::Explain => {
            // A figure over its label, the label in the ⓘ's height: the
            // one with an ⓘ stands level with the others.
            let figure_h = text::LineHeight::default().to_absolute(ts::TITLE.into()).0;
            let figures_h = figure_h + FIGURE_GAP + INFO_H;
            // A figure over what it counts — or, while the project is
            // counted, a quiet bar in its place over the same label.
            let tile = |value: Option<String>,
                        label: String,
                        info: Option<Element<'a, Message>>|
             -> Element<'a, Message> {
                let mut named = row![text(label).size(ts::SMALL).color(theme::dim())]
                    .spacing(4)
                    .height(INFO_H)
                    .align_y(iced::Center);
                if let Some(info) = info {
                    named = named.push(info);
                }
                let figure: Element<'a, Message> = match value {
                    Some(value) => text(value)
                        .size(ts::TITLE)
                        .font(crate::fonts::UI_MEDIUM)
                        .color(theme::fg())
                        .into(),
                    None => container(
                        container(space().width(FIGURE_WAIT.width).height(FIGURE_WAIT.height))
                            .style(theme::chip),
                    )
                    .height(figure_h)
                    .align_y(iced::Center)
                    .into(),
                };
                column![figure, named]
                    .spacing(FIGURE_GAP)
                    .width(Fill)
                    .into()
            };
            // What it will likely take, as three figures of one weight: the
            // calls, their tokens, their money — side by side on the sheet,
            // not each in a box, and nothing under them (where the figures
            // come from, what else explaining builds: the app on itself).
            // Their places stand from the first frame, a count that runs
            // long filling them in: a line saying "Counting…" stood there,
            // and the figures took its place all at once.
            let figures = match estimate {
                Some((n, e)) => {
                    // A model Clew has no prices for: no figure, and why —
                    // with where prices are entered — behind an ⓘ beside its
                    // label, where it was two lines under the figures.
                    let (cost, unpriced) = match e.cost {
                        Some(cost) => (crate::app::usage::money(cost), None),
                        None => (
                            "—".to_string(),
                            Some(super::toolbar::info_tip(tr!(
                                "Clew doesn't know this model's prices. Enter them under Usage and Cost to see what this costs."
                            ))),
                        ),
                    };
                    Some((
                        n,
                        Some(crate::app::setup::about(n)),
                        Some(crate::app::usage::tokens(e.tokens)),
                        Some(cost),
                        unpriced,
                    ))
                }
                // More than one, as nearly every count is.
                None if looking => Some((2, None, None, None, None)),
                None => None,
            };
            body = body.push(match figures {
                Some((n, calls, tokens, cost, unpriced)) => Element::from(
                    row![
                        tile(calls, trn!("AI Call", "AI Calls", n).to_string(), None),
                        tile(tokens, tr!("Tokens").to_string(), None),
                        tile(cost, tr!("Estimated Cost").to_string(), unpriced),
                    ]
                    .spacing(8),
                ),
                // Nothing to count, said in the room the figures take: the
                // sheet is one size whatever its look finds, and does not
                // close up under the pointer when a long one lands on this.
                None => container(text(explain_says).size(ts::BODY).color(theme::fg_muted()))
                    .height(figures_h)
                    .align_y(iced::Center)
                    .into(),
            });
        }
    }

    let (decline, accept, accept_msg, gated) = match mode {
        SetupMode::Open => (
            Message::Project(ProjectMsg::ConsentDenied(root.to_path_buf())),
            tr!("Open"),
            Message::Project(ProjectMsg::ConsentAllowed(root.to_path_buf())),
            true,
        ),
        SetupMode::Manage => (
            Message::Project(ProjectMsg::SetupClose),
            tr!("Apply"),
            Message::Project(ProjectMsg::SetupApply),
            false,
        ),
        SetupMode::Explain => (
            Message::Project(ProjectMsg::SetupClose),
            tr!("Explain"),
            Message::Project(ProjectMsg::SetupApply),
            false,
        ),
    };
    // A first open's Open without setup opens the project, with nothing set up: an
    // answer to the question as Open is, so pressed only once it can have
    // been read. Not opening it at all is the ×, or Escape.
    let (decline_label, decline, decline_gated) = if mode == SetupMode::Open {
        (
            tr!("Open Without Setup"),
            Message::Project(ProjectMsg::OpenWithoutSetup(root.to_path_buf())),
            true,
        )
    } else {
        (tr!("Cancel"), decline, false)
    };
    // Something to do: a first open always opens; Apply needs a tick that
    // does something; Explain, something left to explain.
    let something = match (mode, setup) {
        (SetupMode::Open, _) => true,
        (SetupMode::Manage, Some(s)) => {
            (s.servers && census.is_some_and(|c| c.servers.iter().any(SetupServer::settable)))
                || s.explain
        }
        (SetupMode::Explain, Some(s)) => {
            s.explain && !matches!(census.map(|c| c.calls), Some(Some(0)))
        }
        _ => false,
    };
    // Open sets up what the look found: held until it is in, so it is not
    // pressed for less than the sheet is about to say — nor where the line
    // above it is still settling.
    let ready = (!gated || asked.ready) && something && !looking;
    // Why Apply or Explain has nothing to do, once the look is in.
    let idle: Option<&'static str> = (!something && !looking).then(|| match (mode, setup) {
        (SetupMode::Manage, Some(s))
            if !s.explain
                && !app.connection.is_remote()
                && census.is_some_and(|c| c.servers.is_empty()) =>
        {
            NOTHING_SET_UP
        }
        // Listed, and none of them Clew's to set up: a toolchain to install.
        (SetupMode::Manage, Some(s))
            if !s.explain
                && census.is_some_and(|c| !c.servers.iter().any(SetupServer::settable)) =>
        {
            NOTHING_SETTABLE
        }
        // "Nothing left to explain" read as if all of it had been.
        (SetupMode::Explain, Some(s)) if s.explain && s.no_code && counted == Some(0) => NO_CODE,
        (SetupMode::Explain, Some(s)) if s.explain => NOTHING_TO_EXPLAIN,
        _ => TICK_SOMETHING,
    });
    // A first open's Open answers its question: waiting for the project
    // to be looked at, or for the sheet to be read, what is said for it
    // waits too, told which ([`super::heard::answer_unless`]). Apply and
    // Explain answer none: pressed once there is something to do — said
    // before, told why not (the look still on its way, or nothing ticked
    // to do), and not sent on to Ask behind the sheet.
    let accept_press = if gated {
        let why = if looking {
            Some(LOOKING)
        } else {
            (!asked.ready).then_some(crate::app::onscreen::TOO_SOON)
        };
        super::heard::answer_unless(why, accept, super::heard::Answer::Yes, accept_msg)
    } else if let Some(why) = if looking { Some(LOOKING) } else { idle } {
        super::heard::answer_held(why, accept, super::heard::Answer::Yes, accept_msg)
    } else {
        Some(super::heard::answer(
            accept,
            super::heard::Answer::Yes,
            accept_msg,
        ))
    };
    // Explain spends AI calls: marked so, as every such control is — Fake
    // Run's own sheet's Run among them. It stood bare, under figures that
    // said what it would cost.
    let accept_face: Element<'a, Message> = if mode == SetupMode::Explain {
        let ink = if accept_press.is_some() {
            theme::on_accent()
        } else {
            theme::with_alpha(theme::on_accent(), 0.7)
        };
        super::toolbar::ai_words(accept, ts::BASE, ink)
    } else {
        text(accept).size(ts::BASE).into()
    };
    let accept_button = button(accept_face)
        .style(theme::primary_button)
        .padding([6, 16])
        .on_press_maybe(accept_press);
    // Nothing it could do — every server already set up, nothing left to
    // explain: "Cancel" had nothing to cancel — the sheet only closes.
    let decline_label = if matches!(
        idle,
        Some(NOTHING_SET_UP | NOTHING_SETTABLE | NOTHING_TO_EXPLAIN | NO_CODE)
    ) {
        tr!("Close")
    } else {
        decline_label
    };
    let decline_ready = !decline_gated || asked.ready;
    let decline_button = button(text(decline_label).size(ts::BASE))
        .style(theme::toolbar_button)
        .padding([6, 16])
        // Open without setup opens the project: no "no" to opening it, which
        // the × is; Cancel is. Gated, it waits as the Open does.
        .on_press_maybe(if decline_gated {
            super::heard::said_when(decline_ready, decline_label, decline)
        } else {
            Some(super::heard::answer(
                decline_label,
                super::heard::Answer::No,
                decline,
            ))
        });
    // A first open of a folder with no code, nothing to set up for it: the
    // two buttons did the same — Open alone.
    let nothing_to_set_up = mode == SetupMode::Open
        && setup.is_some_and(|s| s.no_code)
        && census.is_some_and(|c| c.servers.is_empty());
    let decline_button: Element<'a, Message> = if nothing_to_set_up {
        space().into()
    } else if decline_gated {
        // What it leaves out, said where the pointer rests: beside Open, it
        // opened the project too, and said nothing of the ticks it ignored.
        super::toolbar::tip_at(
            crate::ui::fresh::allow(decline_ready, decline_button),
            tr!("Open the project and set nothing up. The choices above are ignored."),
            None,
            iced::widget::tooltip::Position::Top,
        )
    } else {
        decline_button.into()
    };
    // Held while the look is on its way, and a moment so that it is not
    // pressed before the sheet is read: it says nothing of why where the
    // pointer rests.
    let accept_button = crate::ui::fresh::allow(ready, accept_button);
    // Nothing said beside a faded Apply: the ticks over it show what there
    // is to apply — "The language servers are already set up." stood here,
    // under "Ready".
    body = body.push(
        row![space().width(Fill), decline_button, accept_button,]
            .spacing(10)
            .align_y(iced::Center),
    );

    let panel = container(body)
        .width(DIALOG_W)
        .padding(CONFIRM_PAD)
        .style(theme::modal_panel);
    // Fresh for each project asked about: a press held on another's Open is
    // not this one's.
    let panel = crate::ui::placed::placed(&asked, crate::ui::fresh::fresh_for(&root, panel));
    modal(panel, Placement::Center, Backdrop::Dim(None))
}
