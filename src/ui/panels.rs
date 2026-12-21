//! The bottom panel (the debugger), the Ask conversation the floating Ask
//! window holds (`ui::askfloat`), and the calls/imports tabs.

use super::*;
// Explicit macro imports shadow the glob from `super`, disambiguating
// iced's column!/row! from the prelude macros of the same name.
use iced::widget::{column, row};

/// The room round a column of the debug panel, but at its right: what it
/// scrolls runs to its edge, the bar there, and keeps the bar's room clear
/// of its rows ([`super::chrome::BAR_GUTTER`]). Inside the same room at
/// both sides, the bar lay over the ends of the lines.
const DEBUG_COL_PAD: Padding = Padding {
    top: 4.0,
    right: 0.0,
    bottom: 4.0,
    left: 6.0,
};

/// One scrollable column of the debug panel (call stack / variables / output).
pub(crate) fn debug_col(rows: Vec<Element<'_, Message>>) -> Element<'_, Message> {
    container(
        scrollable(
            Column::with_children(rows)
                .spacing(1)
                .width(Fill)
                .padding(iced::padding::right(super::chrome::BAR_GUTTER)),
        )
        .direction(thin_scroll())
        .style(theme::overlay_scrollbar)
        .height(Fill),
    )
    .width(Fill)
    .height(Fill)
    .padding(DEBUG_COL_PAD)
    .into()
}

/// A program's output: [`debug_col`], kept at its end as lines come and
/// as the run ends — its last line, most often the result or the error,
/// was below the pane's foot with nothing to say more was there — and its
/// scrollbar showing, faintly, while there is more than the pane holds.
/// The call stack's heading, set in as far as its frames' names are (their
/// rows' padding): flush with the column's edge, it stood out to the left
/// of everything under it.
pub(crate) fn stack_heading<'a>() -> Element<'a, Message> {
    container(super::explain_view::section_label(tr!("CALL STACK")))
        .padding(Padding {
            left: STACK_ROW_PAD_X,
            ..Padding::ZERO
        })
        .into()
}

/// A call stack row's padding either side: its name and place set in from
/// the hover band it draws.
pub(crate) const STACK_ROW_PAD_X: f32 = 6.0;
/// And over and under its two lines: a frame's name stands nearer its own
/// place than the next frame's name does — at 1, a place was as near the
/// name under it as its own.
pub(crate) const STACK_ROW_PAD_Y: f32 = 3.0;

/// A debugger control's side: as the strip's buttons, a little smaller
/// for the panel's header row.
pub(crate) const CONTROL_BTN: f32 = 26.0;
/// Its glyph's size.
pub(crate) const CONTROL_GLYPH: f32 = 16.0;
/// The gap between two of them.
pub(crate) const CONTROL_GAP: f32 = 2.0;

/// What `n` debugger controls in a row take.
pub(crate) fn step_controls_w(n: usize) -> f32 {
    n as f32 * CONTROL_BTN + n.saturating_sub(1) as f32 * CONTROL_GAP
}

/// A debugger control — Continue, a step, Stop — drawn as its glyph alone,
/// the way the IDEs draw them, so a reader who has stepped through code
/// anywhere knows it on sight; its `name` and `key` where the pointer
/// rests. One that can do nothing now is faded, and named with no key
/// that would do nothing too, and no line saying why.
/// Voice knows it by its name, as a reader would say it.
pub(crate) fn step_control<'a>(
    glyph: Glyph,
    name: &'a str,
    key: Option<&str>,
    msg: Message,
    able: bool,
) -> Element<'a, Message> {
    let mark = if able {
        glyph::icon(glyph, theme::fg(), CONTROL_GLYPH)
    } else {
        glyph::icon_faded(
            glyph,
            theme::fg(),
            CONTROL_GLYPH,
            super::toolbar::DISABLED_OPACITY,
        )
    };
    let mut b = button(
        container(mark)
            .width(Fill)
            .height(Fill)
            .align_x(iced::Center)
            .align_y(iced::Center),
    )
    .style(theme::icon_button(false))
    .padding(0)
    .width(Length::Fixed(CONTROL_BTN))
    .height(Length::Fixed(CONTROL_BTN));
    if able {
        b = b.on_press(super::heard::said(name, msg));
    }
    super::toolbar::tip_at(
        b,
        name,
        key.filter(|_| able).map(crate::keymap::local_keys),
        tooltip::Position::Top,
    )
}

fn output_col(rows: Vec<Element<'_, Message>>) -> Element<'_, Message> {
    container(
        scrollable(
            Column::with_children(rows)
                .spacing(1)
                .width(Fill)
                .padding(iced::padding::right(super::chrome::BAR_GUTTER)),
        )
        .direction(thin_scroll())
        .anchor_bottom()
        .style(theme::cue_scrollbar)
        .height(Fill),
    )
    .width(Fill)
    .height(Fill)
    .padding(DEBUG_COL_PAD)
    .into()
}

/// Room right of the panel's ×, at its head's right end. The status bar's
/// toggle stands under that × ([`super::statusbar()`]).
pub(crate) const HEAD_PAD_RIGHT: f32 = 6.0;

/// The collapsible bottom panel: a tab for every run — of the program (Run,
/// Debug) and worked out by the model (Fake Run, Fake Debug) — open at
/// once, in the order they were opened, the one on screen drawn below its
/// tab. (Ask floats over the code instead: `ui::askfloat`.)
pub(crate) fn bottom_panel(app: &App) -> Element<'_, Message> {
    use crate::app::state::{PanelKind, RunTab};
    let kind = app.panel_kind_shown();
    let faces = app.run_tab_faces();
    let shown = app.shown_run_tab();
    // A proof being stepped through shows while no run has a tab.
    let proof = faces.is_empty() && app.proj.proof.is_some();
    // The runs with none to show have a title where their tabs would be.
    let titled = kind == PanelKind::Runs && faces.is_empty();
    // A walkthrough's step, read here: the tour and the stop it is at.
    let walk = (kind == PanelKind::Walk)
        .then(|| app.proj.walk.open_tour())
        .flatten()
        .and_then(|wt| {
            let at = app.proj.walk.step.min(wt.steps.len().saturating_sub(1));
            wt.steps.get(at).map(|step| (wt, at, step))
        });
    let head: Element<'_, Message> = if let Some((_, _, step)) = walk {
        // The stop's name where a run's tabs are, at their size, and its
        // file after it: what the sidebar's pane names over the same
        // words. Cut at the head's controls where the two run longer.
        container(
            row![
                container(glyph::icon(Glyph::Compass, theme::fg_bright(), TAB_ICON))
                    .center(TAB_ICON_BOX),
                text(super::sidebar::step_title(step))
                    .size(ts::SMALL)
                    .color(theme::fg_bright())
                    .wrapping(Wrapping::None),
                space().width(4),
                super::sidebar::step_file(app, step.file.clone(), Wrapping::None),
            ]
            .spacing(6)
            .align_y(iced::Center),
        )
        .padding([5, 12])
        .width(Fill)
        .clip(true)
        .into()
    } else if kind == PanelKind::Terminals {
        let terminals = &app.proj.terminals;
        let shown = terminals.shown().map(|t| t.tab);
        tab_strip(
            terminals
                .open
                .iter()
                .zip(terminals.labels())
                .map(|(t, label)| terminal_tab(t, label, shown == Some(t.tab)))
                .collect(),
        )
    } else if titled {
        container(
            row![
                // At the run tabs' size: the title a tab would be.
                container(glyph::icon(Glyph::Debug, theme::fg_bright(), TAB_ICON))
                    .center(TAB_ICON_BOX),
                text(if proof {
                    tr!("Proof")
                } else {
                    tr!("Run and Debug")
                })
                .size(ts::SMALL)
                .color(theme::fg_bright()),
            ]
            .spacing(6)
            .align_y(iced::Center),
        )
        .padding([5, 12])
        .into()
    } else {
        let labels = run_tab_labels(&faces);
        let tabs = faces
            .iter()
            .zip(labels)
            .map(|(face, label)| run_tab(face, label, shown == Some(face.tab)))
            .collect::<Vec<_>>();
        tab_strip(tabs)
    };
    // The × every panel is put away by (`chrome::close_button`): a chevron
    // of its own, a third of its size, read as some other control. With no
    // words where the pointer rests: a × says what it does, and "Hide the
    // panel. Run or Debug shows it again." came up over the run's tabs at
    // every pass of the pointer. Voice and the command bar know it by name.
    let collapse: Element<'_, Message> =
        button(container(glyph::icon(Glyph::Close, theme::fg_muted(), 14.0)).center(Fill))
            .style(theme::icon_button(false))
            .width(super::chrome::CLOSE_SIDE)
            .height(super::chrome::CLOSE_SIDE)
            .padding(0)
            .on_press(super::heard::said(
                tr!("Hide Panel"),
                Message::Window(WindowMsg::CollapseBottom),
            ))
            .into();
    // The head's controls in the room it keeps over and under them; its
    // tabs, beside them, take its whole height ([`tab_strip`]).
    let mut controls = row![].spacing(2).align_y(iced::Center);
    // Another terminal, where the terminals are: at the strip's end, its
    // place the same however many tabs there are.
    if kind == PanelKind::Terminals {
        let said = tr!("New Terminal");
        controls = controls.push(super::toolbar::tip_at(
            button(container(glyph::icon(Glyph::Plus, theme::fg_muted(), 14.0)).center(Fill))
                .style(theme::icon_button(false))
                .width(super::chrome::CLOSE_SIDE)
                .height(super::chrome::CLOSE_SIDE)
                .padding(0)
                .on_press(super::heard::said(
                    said,
                    Message::Terminal(crate::TerminalMsg::New),
                )),
            said,
            None,
            tooltip::Position::Top,
        ));
    }
    // A walkthrough's step: the tour walked from here, as in the
    // sidebar's pane — started over, and a stop back or on, the count
    // between them as wide at every stop.
    if let Some((wt, at, _)) = walk {
        let n = wt.steps.len();
        let said = super::chrome::nth_of(at + 1, n);
        controls = controls
            .push(super::chrome::panel_action(
                Glyph::Restart,
                tr!("Start Over"),
                wt.walked_on()
                    .then(|| Message::Walk(WalkMsg::ClearRecord(wt.scope.clone()))),
            ))
            .push(super::chrome::panel_action(
                Glyph::ChevronLeft,
                tr!("Previous Step"),
                (at > 0).then_some(Message::Walk(WalkMsg::Step(-1))),
            ))
            .push(super::steady::slot(
                text(said.clone()).size(ts::SMALL).color(theme::dim()),
                &said,
                &[&super::chrome::nth_of(n, n)],
                ts::SMALL,
            ))
            .push(super::chrome::panel_action(
                Glyph::ChevronRight,
                tr!("Next Step"),
                (at + 1 < n).then_some(Message::Walk(WalkMsg::Step(1))),
            ));
    }
    let controls = controls
        .push(space().width(HEAD_KINDS_GAP))
        .push(panel_kinds(app, kind))
        .push(space().width(HEAD_KINDS_GAP))
        .push(collapse)
        .padding(Padding {
            top: HEAD_PAD_Y,
            right: HEAD_PAD_RIGHT,
            bottom: HEAD_PAD_Y,
            left: 0.0,
        });
    let mut tabs = row![container(head).padding(Padding {
        left: 6.0,
        ..Padding::ZERO
    })]
    .spacing(2)
    .align_y(iced::Center);
    if titled {
        tabs = tabs.push(space().width(Fill));
    }
    let tabs = tabs.push(controls);

    let content: Element<'_, Message> = match (kind, shown) {
        (PanelKind::Walk, _) if walk.is_some() => match walk {
            Some((wt, ..)) => super::sidebar::walk_panel(app, wt),
            None => slot(),
        },
        (PanelKind::Terminals, _) => super::terminal::view(app),
        (_, Some(RunTab::Real(_))) => debug_panel(app),
        (_, Some(RunTab::Fake(_))) => fake_panel(app),
        (_, None) if proof => super::proof::proof_panel(app),
        (_, None) => nothing_running(app),
    };

    container(column![tabs, hairline(), content].height(Fill))
        .height(Fill)
        .style(theme::on_sheet)
        .into()
}

/// Room either side of the panel's picker of kinds, in its head: more than
/// between the tabs, which it is not one of.
const HEAD_KINDS_GAP: f32 = 4.0;

/// The panel's kinds, picked between left of its ×: its runs, and its
/// terminals — each with tabs of its own, so that a shell's tab does not
/// stand among the runs' — and the step of the walkthrough being walked.
/// The margin's picker, in the panel's head. With nowhere for a shell to
/// start, Terminal stays, faded, and says why; with no tour open,
/// Walkthrough stays, faded.
fn panel_kinds(app: &App, kind: crate::app::state::PanelKind) -> Element<'_, Message> {
    use super::sheet::GlyphSegment;
    use crate::app::state::PanelKind;
    let why = app.terminal_why_not();
    let pick = |kind| Message::Window(WindowMsg::ShowPanel(kind));
    super::sheet::glyph_trough(
        [
            GlyphSegment {
                glyph: Glyph::Debug,
                label: tr!("Run and Debug"),
                keys: None,
                chosen: kind == PanelKind::Runs,
                press: Some(pick(PanelKind::Runs)),
            },
            GlyphSegment {
                glyph: Glyph::Prompt,
                label: tr!("Terminal"),
                // Its key, while it can be pressed: one that would do
                // nothing is not offered.
                keys: why
                    .is_none()
                    .then(|| app.keymap.chord(crate::keymap::Action::Terminal).caps()),
                chosen: kind == PanelKind::Terminals,
                press: why.is_none().then(|| pick(PanelKind::Terminals)),
            },
            GlyphSegment {
                glyph: Glyph::Compass,
                label: tr!("Walkthrough"),
                keys: None,
                chosen: kind == PanelKind::Walk,
                press: app.walk_panel_able().then(|| pick(PanelKind::Walk)),
            },
        ],
        tooltip::Position::Top,
    )
}

/// The room the panel's head keeps over and under its controls, and how
/// tall that makes it.
const HEAD_PAD_Y: f32 = 2.0;
const HEAD_H: f32 = super::chrome::CLOSE_SIDE + 2.0 * HEAD_PAD_Y;

/// A category's tabs in the panel's head, scrolled sideways where there
/// are more than fit: the strip as tall as the head, its tabs in the
/// middle of it, so that its bar runs along the head's foot, clear of
/// them. As tall as its tabs, the strip had its bar across the foot of
/// their names.
fn tab_strip<'a>(tabs: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    scrollable(row(tabs).spacing(4).height(Fill).align_y(iced::Center))
        .direction(iced::widget::scrollable::Direction::Horizontal(
            iced::widget::scrollable::Scrollbar::new()
                .width(3)
                .scroller_width(3),
        ))
        .style(theme::overlay_scrollbar)
        .width(Fill)
        .height(Length::Fixed(HEAD_H))
        .into()
}

/// A terminal's tab: the prompt, its name, and the × that closes it, as a
/// run's tab is made. Where its shell gave it a title, that is said where
/// the pointer rests.
fn terminal_tab<'a>(
    terminal: &crate::app::terminal::Terminal,
    label: String,
    shown: bool,
) -> Element<'a, Message> {
    let color = if shown {
        theme::fg()
    } else {
        theme::fg_muted()
    };
    // One whose connection failed is marked as a run that failed is, and
    // says so where the pointer rests.
    let (mark, tip) = if terminal.lost {
        (
            Some(theme::danger()),
            Some(format!("{label} ({})", tr!("failed"))),
        )
    } else {
        (None, terminal.title.clone())
    };
    panel_tab(
        tab_icon(Glyph::Prompt, color, mark),
        label,
        tip,
        shown,
        Message::Terminal(crate::TerminalMsg::Show(terminal.tab)),
        Message::Terminal(crate::TerminalMsg::Close(terminal.tab)),
    )
}

/// The four ways to run, as the strip has them: what the empty panel offers.
/// Set as every empty view is (`sidebar::empty_state`) — its mark, its
/// title, its way on under them — with the four ways where that has its
/// one: a title alone, in no mark, read as a second style.
fn nothing_running(app: &App) -> Element<'_, Message> {
    use super::toolbar::{StripTool, strip_tool_able};
    // What the model works out (Fake Run, Fake Debug) marked as every AI
    // command is: its own glyph, in the accent. One that can do nothing
    // now stays, faded, and says why where the pointer rests, as its
    // button on the strip does: the strip's toggle shows this panel with
    // no folder open too, and all four looked ready there.
    let start = |g: Glyph, tool: StripTool, label: &'static str, msg: Message| {
        let tint = if matches!(tool, StripTool::FakeRun | StripTool::FakeDebug) {
            theme::accent()
        } else {
            theme::fg_muted()
        };
        let able = strip_tool_able(app, tool);
        let mark = if able {
            glyph::icon(g, tint, 13.0)
        } else {
            glyph::icon_faded(g, tint, 13.0, super::toolbar::DISABLED_OPACITY)
        };
        let way = button(
            row![mark, text(label).size(ts::BODY).wrapping(Wrapping::None),]
                .spacing(6)
                .align_y(iced::Center),
        )
        .style(theme::toolbar_button)
        .padding([4, 10])
        .on_press_maybe(able.then(|| super::heard::said(label, msg)));
        Element::from(way)
    };
    center(
        column![
            glyph::icon(Glyph::Debug, theme::empty_state_icon(), 42.0),
            space().height(6),
            text(tr!("Nothing Is Running"))
                .size(ts::EMPHASIS)
                .color(theme::fg()),
            space().height(10),
            row![
                start(
                    Glyph::Play,
                    StripTool::Run,
                    tr!("Run"),
                    Message::Debug(DebugMsg::Run)
                ),
                start(
                    Glyph::FakeRun,
                    StripTool::FakeRun,
                    tr!("Fake Run"),
                    Message::Fake(crate::FakeMsg::AtCaret { debug: false })
                ),
                start(
                    Glyph::Debug,
                    StripTool::Debug,
                    tr!("Debug"),
                    Message::Debug(DebugMsg::Start)
                ),
                start(
                    Glyph::FakeDebug,
                    StripTool::FakeDebug,
                    tr!("Fake Debug"),
                    Message::Fake(crate::FakeMsg::AtCaret { debug: true })
                ),
            ]
            .spacing(6)
            .wrap(),
        ]
        .spacing(4)
        .align_x(iced::Center)
        .max_width(560),
    )
    .padding(20)
    .into()
}

/// Each tab's name: what it runs, numbered where two runs of the same kind
/// run the same thing ("main.py", "main.py (2)").
pub(crate) fn run_tab_labels(faces: &[crate::app::runs::TabFace]) -> Vec<String> {
    use crate::app::state::RunTab;
    let kind = |f: &crate::app::runs::TabFace| (matches!(f.tab, RunTab::Fake(_)), f.plain);
    faces
        .iter()
        .enumerate()
        .map(|(i, face)| {
            let before = faces[..i]
                .iter()
                .filter(|f| kind(f) == kind(face) && f.name == face.name)
                .count();
            match before {
                0 => face.name.clone(),
                n => format!("{} ({})", face.name, n + 1),
            }
        })
        .collect()
}

/// What a tab's run is, said: its kind and its name ("Debug main.py").
pub(crate) fn run_tab_said(face: &crate::app::runs::TabFace, label: &str) -> String {
    use crate::app::state::RunTab;
    match (face.tab, face.plain) {
        (RunTab::Real(_), true) => tr!("Run {name}", name = label),
        (RunTab::Real(_), false) => tr!("Debug {name}", name = label),
        (RunTab::Fake(_), true) => tr!("Fake Run {name}", name = label),
        (RunTab::Fake(_), false) => tr!("Fake Debug {name}", name = label),
    }
}

use super::chrome::{TAB_ICON, TAB_ICON_BOX};
/// The mark's size, its ring in the panel's ground included.
const TAB_MARK: f32 = 8.0;

/// One tab: the kind of run by its icon (the strip's own), with a mark of
/// how it is doing on the icon's corner, what it runs, and a × that ends
/// and closes it — the three in one tab. The × stood outside the tab, as
/// though it were the next control along, and the mark took a slot of its
/// own after the name that stood empty once the run had ended.
fn run_tab<'a>(
    face: &crate::app::runs::TabFace,
    label: String,
    shown: bool,
) -> Element<'a, Message> {
    use crate::app::runs::TabState;
    use crate::app::state::RunTab;
    let g = match (face.tab, face.plain) {
        (RunTab::Real(_), true) => Glyph::Play,
        (RunTab::Real(_), false) => Glyph::Debug,
        (RunTab::Fake(_), true) => Glyph::FakeRun,
        (RunTab::Fake(_), false) => Glyph::FakeDebug,
    };
    let color = if shown {
        theme::fg()
    } else {
        theme::fg_muted()
    };
    let (mark, state): (Option<iced::Color>, &str) = match face.state {
        TabState::Starting => (Some(theme::dim()), tr!("starting")),
        TabState::Running => (Some(theme::success()), tr!("running")),
        TabState::Paused => (Some(theme::warning()), tr!("paused")),
        TabState::Done => (None, tr!("ended")),
        TabState::Failed => (Some(theme::danger()), tr!("failed")),
    };
    let icon = tab_icon(g, color, mark);
    // Said with its kind — "Run main.py", "Debug main.py": a run and a debug
    // of one program read the same, "main.py", told apart only by an icon.
    let said = run_tab_said(face, &label);
    let tip = format!("{said} ({state})");
    panel_tab(
        icon,
        said,
        Some(tip),
        shown,
        Message::Debug(DebugMsg::ShowTab(face.tab)),
        Message::Debug(DebugMsg::CloseTab(face.tab)),
    )
}

/// A tab's icon, with how what it stands for is doing as a `mark` on its
/// lower corner, ringed in the panel's ground so that it reads apart from
/// the icon it sits on: no room of its own, so the tab neither grows nor
/// leaves a gap as the mark comes and goes.
fn tab_icon<'a>(g: Glyph, color: iced::Color, mark: Option<iced::Color>) -> Element<'a, Message> {
    let icon = container(glyph::icon(g, color, TAB_ICON)).center(TAB_ICON_BOX);
    match mark {
        Some(c) => stack![
            icon,
            container(container(space().width(TAB_MARK).height(TAB_MARK)).style(
                move |_: &iced::Theme| container::Style {
                    background: Some(c.into()),
                    border: iced::Border {
                        radius: (TAB_MARK / 2.0).into(),
                        width: 1.5,
                        color: theme::bg(),
                    },
                    ..Default::default()
                }
            ))
            .width(TAB_ICON_BOX)
            .height(TAB_ICON_BOX)
            .align_x(iced::alignment::Horizontal::Right)
            .align_y(iced::alignment::Vertical::Bottom),
        ]
        .into(),
        None => icon.into(),
    }
}

/// One tab of the panel's head: `icon`, what it is `said` to be, and a ×
/// that closes it — the three in one tab, of a run and of a terminal
/// alike. `tip`: what it says where the pointer rests, where that is more
/// than its name.
fn panel_tab<'a>(
    icon: Element<'a, Message>,
    said: String,
    tip: Option<String>,
    shown: bool,
    show: Message,
    close: Message,
) -> Element<'a, Message> {
    let color = if shown {
        theme::fg()
    } else {
        theme::fg_muted()
    };
    let pick = super::chrome::closable_tab(
        icon,
        text(said.clone())
            .size(ts::SMALL)
            .color(color)
            .wrapping(Wrapping::None)
            .into(),
        Some(&said),
        shown,
        show,
        (tr!("Close {name}", name = said.clone()), close),
        tooltip::Position::Top,
    );
    match tip {
        Some(tip) => super::toolbar::tip_at(pick, tip, None, tooltip::Position::Top),
        None => pick,
    }
}

/// The bottom debugger panel: status + step controls, and four columns —
/// call stack (click a frame to jump), variables, watches, and program output.
pub(crate) fn debug_panel(app: &App) -> Element<'_, Message> {
    use crate::{DebugCmd, DebugStatus};
    let Some(session) = app.debug.session.as_ref() else {
        return space().into();
    };
    // A plain run (Run, not Debug) never stops: no stack, no variables, no
    // watches, nothing to step — its output, and how it ended.
    let plain = app.debug.no_debug;
    // A debug run that ended with nothing left to show of a stop is laid
    // out the same — its empty stack and variables took half the panel,
    // or two thirds of it once it had stopped, its output wrapped a word a
    // line beside them — though it is still a debug run, to run again as
    // one, its stops still there to walk.
    let output_only = plain
        || (session.status == DebugStatus::Terminated
            && session.frames.is_empty()
            && session.scopes.is_empty());
    let build_failed = app.debug.build_failed.contains(&app.debug.tab);
    let not_run = app.debug.not_run.contains(&app.debug.tab);
    let (status_txt, status_color) = match (session.status, session.exit_code) {
        // Cargo could not build it: it never ran.
        (DebugStatus::Terminated, _) if build_failed => {
            (tr!("build failed").to_string(), theme::danger())
        }
        // It never started: its debugger did not, or the test asked for
        // was not found in what was built. Red, as its tab's mark is.
        // "not run", in yellow beside "Run", was read as nothing at all.
        (DebugStatus::Terminated, _) if not_run => {
            (tr!("did not start").to_string(), theme::danger())
        }
        (DebugStatus::Launching, _) => (tr!("launching…").to_string(), theme::dim()),
        (DebugStatus::Running, _) => (tr!("running").to_string(), theme::success()),
        // Paused, as its tab says: "stopped" is what Stop leaves.
        (DebugStatus::Stopped, _) => (tr!("paused").to_string(), theme::warning()),
        (DebugStatus::Terminated, Some(code)) => (
            tr!("exited with code {code}", code = code).to_string(),
            if code == 0 {
                theme::dim()
            } else {
                theme::danger()
            },
        ),
        // Stopped with Stop: said so, Run and Debug alike — "finished" said
        // the program ran to its end beside "Stopped before the program
        // printed anything", and Debug said "terminated" of the same act.
        (DebugStatus::Terminated, None) if app.debug.stopped_by_reader => {
            (tr!("stopped by you").to_string(), theme::dim())
        }
        (DebugStatus::Terminated, None) if plain => (tr!("finished").to_string(), theme::dim()),
        (DebugStatus::Terminated, None) => (tr!("terminated").to_string(), theme::dim()),
    };
    let stopped = session.status == DebugStatus::Stopped;
    let ended = session.status == DebugStatus::Terminated;
    let status_w = super::steady::width_of(&status_txt, ts::SMALL, crate::fonts::UI);

    // Each control its glyph alone, as the IDEs draw a debugger's: its
    // name and key where the pointer rests. Read as words ("▶ Continue",
    // "↪ Over"), they took a row of their own under the header.
    let step = |glyph: Glyph, name: &'static str, key: &'static str, cmd: DebugCmd| {
        step_control(
            glyph,
            name,
            Some(key),
            Message::Debug(DebugMsg::Control(cmd)),
            stopped,
        )
    };
    // Ended, Stop gives way to running it again, as it was, in its tab:
    // in the same place, the same size, so nothing beside it moves.
    let stop = if ended {
        step_control(
            Glyph::Restart,
            if plain {
                tr!("Run Again")
            } else {
                tr!("Debug Again")
            },
            None,
            Message::Debug(DebugMsg::Again),
            true,
        )
    } else {
        step_control(
            Glyph::Stop,
            tr!("Stop"),
            Some("⇧F5"),
            Message::Debug(DebugMsg::Stop),
            true,
        )
    };
    // What this run was given, where it is set: its row's settings, at
    // the row's end as in Run's menu. A run with none of its own to set (a
    // test, a remote project's) keeps the control, off.
    let ran_row = app.ran_row();
    let settings_name = match &ran_row {
        Some((target, _)) => super::toolbar::run_settings_name(target),
        None => tr!("Edit Configuration"),
    };
    let settings = step_control(
        Glyph::Settings,
        settings_name,
        None,
        Message::Debug(DebugMsg::ConfigureRan),
        ran_row.is_some(),
    );
    let controls = if output_only {
        row![stop, settings]
    } else {
        row![
            step(Glyph::Continue, tr!("Continue"), "F5", DebugCmd::Continue),
            step(Glyph::StepOver, tr!("Step Over"), "F10", DebugCmd::StepOver),
            step(Glyph::StepInto, tr!("Step Into"), "F11", DebugCmd::StepIn),
            step(Glyph::StepOut, tr!("Step Out"), "⇧F11", DebugCmd::StepOut),
            stop,
            settings,
        ]
    }
    .spacing(CONTROL_GAP)
    .align_y(iced::Center);
    // Clear of the Ask card in the corner: it sat over Continue, Step and
    // Stop (the panel's foot is the status bar's top; its header, some 40
    // px under the panel's top).
    let panel_top = app.window_height - super::STATUSBAR_H - app.bottom_shown_height();
    let reach = super::askfloat::card_reach(
        app,
        app.window_width - super::toolbar::STRIP_W,
        panel_top + 44.0,
    );
    // What the controls take, and what is said before them at the least
    // (the run, its state, the trace and Walk this run): where the panel
    // left of the card holds less, the controls go under it, on a row of
    // their own. Clipped to fit, everything said before them went — "Walk
    // this run" with it — whenever the Ask card was open at a laptop's
    // width.
    let w = |s: &str, size: f32| super::steady::width_of(s, size, crate::fonts::UI);
    let controls_w = step_controls_w(if output_only { 2 } else { 6 });
    // Every gap of its row counted (the note's slot, empty, keeps its two),
    // and the hover switch where it is shown: two gaps short and without
    // it, the header stayed on one row where it cut Walk this run.
    let said_w = w(if plain { tr!("Run") } else { tr!("Debug") }, ts::BASE)
        + 4.0 * 8.0
        + status_w
        + if plain { 0.0 } else { trace_control_w(app) }
        + hover_eval_w(app);
    let sidebar = if app.show_left_sidebar {
        app.sidebar_width
    } else {
        0.0
    };
    // Less the panel's own padding, either side.
    let panel_w = app.window_width
        - super::toolbar::STRIP_W
        - super::sheet::SHEET_GAP
        - sidebar
        - 2.0 * DEBUG_PANEL_PAD_X;
    let stacked = panel_w - reach < said_w + 21.0 + controls_w;
    // What ran instead, named, where the file read does not run itself.
    let ran_note: Option<String> = app.debug.ran_for.as_deref().map(|file| {
        let program = app
            .debug
            .session
            .as_ref()
            .filter(|_| !app.connection.is_remote())
            .and_then(|s| s.program.file_name())
            .map(|n| n.to_string_lossy().into_owned());
        match program {
            Some(program) => tr!(
                "{file} does not run on its own, so {program} ran",
                file = file,
                program = program
            ),
            None => tr!("{file} does not run on its own", file = file),
        }
    });
    // Said on the header's row where it fits there whole; else on a line
    // of its own under the header, whole: in French, beside the longer
    // step controls, it was cut to "pricing.py ne s’exécute p…", or not
    // shown at all, at a desktop's width.
    let note_room = if stacked {
        panel_w - reach - said_w
    } else {
        panel_w - reach - said_w - 21.0 - controls_w
    };
    let note_inline = ran_note
        .as_deref()
        .is_none_or(|n| w(n, ts::SMALL) + 8.0 <= note_room);
    // The controls whole at the right; what is said before them takes the
    // room left, cut short where a language's words need more.
    let said = container(
        row![
            text(if plain { tr!("Run") } else { tr!("Debug") })
                .size(ts::BASE)
                .color(theme::fg())
                .wrapping(Wrapping::None),
            // Its state, and what is said after it, on the baseline of
            // the run's name: small words beside larger ones.
            super::steady::on_baseline(
                text(status_txt)
                    .size(ts::SMALL)
                    .color(status_color)
                    .wrapping(Wrapping::None),
                ts::BASE,
                ts::SMALL,
            ),
            // Picked for the file being read, which does not run itself:
            // said here, with the run, for as long as it is shown.
            // What ran instead, named: the reader had to work it out from
            // the tab's name.
            match ran_note.clone().filter(|_| note_inline) {
                Some(said) => {
                    // Cut short with an ellipsis where it still meets less
                    // room than measured (a font's rounding): whole where
                    // the pointer rests; with too little room to say
                    // anything ("pricin…", or "…" alone in Chinese), it is
                    // not shown at all.
                    super::steady::on_baseline(
                        container(iced::widget::responsive(move |room| {
                            let cut = super::steady::elide_end(
                                &said,
                                ts::SMALL,
                                crate::fonts::UI,
                                room.width,
                            );
                            if cut == said {
                                return text(cut)
                                    .size(ts::SMALL)
                                    .color(theme::dim())
                                    .wrapping(Wrapping::None)
                                    .into();
                            }
                            if room.width < RAN_NOTE_MIN_W {
                                return space().into();
                            }
                            super::toolbar::tip_wrapped(
                                text(cut)
                                    .size(ts::SMALL)
                                    .color(theme::dim())
                                    .wrapping(Wrapping::None),
                                said.clone(),
                                iced::widget::tooltip::Position::Top,
                            )
                        }))
                        .width(Fill)
                        // Its line's own height, to the part of a pixel:
                        // rounded up, the note stood that part off the
                        // baseline its state is on.
                        .height(Length::Fixed(ts::SMALL * 1.3)),
                        ts::BASE,
                        ts::SMALL,
                    )
                }
                None => Element::from(space().width(Fill)),
            },
            // A plain run never stops: no trace to count, nor to walk.
            if plain {
                Element::from(space().width(0))
            } else {
                trace_control(app)
            },
            hover_eval_control(app),
        ]
        .spacing(8)
        .align_y(iced::Center),
    )
    .width(Fill)
    .clip(true);
    // A rule between what is said and the stepping controls: "Walk this
    // run", an AI call, sat against Continue, where steps are clicked fast.
    let rule = container(space().width(1).height(16)).style(|_: &iced::Theme| {
        iced::widget::container::Style {
            background: Some(theme::hairline().into()),
            ..Default::default()
        }
    });
    let header: Element<'_, Message> = if stacked {
        container(
            column![
                said,
                row![space().width(Fill), controls].align_y(iced::Center),
            ]
            .spacing(4),
        )
        .padding(Padding {
            right: reach,
            ..Padding::ZERO
        })
        .into()
    } else {
        // The rule only where the run says something beside its controls
        // (the trace, Walk this run): before a plain run's one control, at
        // the far end of an empty row, it was a stray line.
        let mut line = row![said].spacing(10).align_y(iced::Center);
        if !plain {
            line = line.push(rule);
        }
        container(line.push(controls))
            .padding(Padding {
                right: reach,
                ..Padding::ZERO
            })
            .into()
    };

    // Call stack — click a frame to jump to its source.
    let mut stack_rows: Vec<Element<'_, Message>> = vec![stack_heading()];
    // The stack's column: two parts of the panel's, less the gaps between
    // the columns, the column's own padding (`debug_col`'s 6 a side), its
    // rows' padding (6 a side) and a pixel's rounding — the column's
    // padding uncounted, "pricing.py:20" lost its last digit uncut.
    let portions = if session.output.is_empty() {
        12.0
    } else {
        14.0
    };
    // The columns keep clear of the Ask card in the corner, as the header's
    // controls do: over them, it hid the watches and the output whole.
    let cols_reach = super::askfloat::card_reach(
        app,
        app.window_width - super::toolbar::STRIP_W,
        app.window_height - super::STATUSBAR_H,
    );
    let cols_w = panel_w - cols_reach;
    let stack_room = ((cols_w - 3.0 * 6.0) * 2.0 / portions - 2.0 * 6.0 - 12.0 - 2.0).max(0.0);
    // The output takes the room a run's lines need: half the panel beside
    // the debugger's three columns, all of it for a plain run.
    // The variables, what a reader opens the debugger for, take twice a
    // column's room — and the output's, while the program has printed
    // nothing: values were cut at 180 px beside an empty column.
    let quiet = session.output.is_empty();
    // And the watches, a share of that room when there are any: their
    // values were cut to a few letters beside the empty output. The
    // columns' shares add up the same either way, the call stack's too.
    let (vars_portion, watch_portion) = match (quiet, app.debug.watches.is_empty()) {
        (true, false) => (5, 3),
        (true, true) => (6, 2),
        (false, _) => (4, 2),
    };
    // Each column's room for its words, as the stack's: what does not fit
    // is cut with an ellipsis — cut at the column's edge, "0x7ffb69015i"
    // and "_run_module_as_ma" read as whole.
    let column_room = |portion: u16| {
        ((cols_w - 3.0 * 6.0) * f32::from(portion) / portions - 2.0 * 6.0 - 12.0 - 2.0).max(0.0)
    };
    let vars_room = column_room(vars_portion);
    let watch_room = column_room(watch_portion);
    // The frame the stop is shown at — its variables beside it, its line
    // in the code — marked: at a Rust panic it is not the top one.
    let shown_at = session.current.as_ref().and_then(|(path, line)| {
        session
            .frames
            .iter()
            .position(|f| f.path.as_ref() == Some(path) && f.line == *line)
    });
    for (i, f) in session.frames.iter().enumerate() {
        let loc = f
            .path
            .as_ref()
            .map(|p| format!("{}:{}", rel_of(app, p), f.line))
            .unwrap_or_default();
        // Cut from its start where it does not fit, so its file and line
        // stay: cut at its end, "teashop/checkout.py:" lost the line, the
        // one thing a reader looks at it for. Whole on hover.
        let shown = super::steady::elide_start(&loc, ts::CAPTION, crate::fonts::UI, stack_room);
        let name = super::steady::cut(&f.name, stack_room, ts::SMALL, crate::fonts::UI);
        let cut = shown != loc || name != f.name;
        // A frame with no source of the program's (the JDK's, libc's, a
        // runtime's) dimmed: the reader's own frames stand out among them.
        let name_color = match f.path {
            Some(_) => theme::accent(),
            None => theme::dim(),
        };
        let mut b = button(
            column![
                text(name)
                    .size(ts::SMALL)
                    .color(name_color)
                    .wrapping(Wrapping::None),
                text(shown)
                    .size(ts::CAPTION)
                    .color(theme::dim())
                    .wrapping(Wrapping::None),
            ]
            .spacing(0),
        )
        .style(theme::list_row(shown_at == Some(i) && i > 0))
        .width(Fill)
        .padding([STACK_ROW_PAD_Y, STACK_ROW_PAD_X]);
        if let Some(p) = f.path.clone() {
            b = b.on_press(super::heard::said(
                &f.name,
                Message::Graph(GraphMsg::OverlayOpenAt {
                    abs: p,
                    line: f.line,
                }),
            ));
        }
        stack_rows.push(if cut {
            super::toolbar::tip_at(
                b,
                format!("{}  {loc}", f.name),
                None,
                tooltip::Position::Bottom,
            )
        } else {
            b.into()
        });
    }

    // Variables — each scope with its name = value rows.
    let mut var_rows: Vec<Element<'_, Message>> =
        vec![super::explain_view::section_label(tr!("VARIABLES"))];
    for sc in &session.scopes {
        // A scope's name ("Locals") over its rows, as words — not as
        // another heading under the column's.
        var_rows.push(
            text(adapter_name(&sc.name))
                .size(ts::SMALL)
                .color(theme::fg_muted())
                .into(),
        );
        push_var_rows(app, &sc.vars, 0, vars_room, &mut var_rows);
    }

    // Program output.
    let mut out_rows: Vec<Element<'_, Message>> = Vec::new();
    for (cat, txt) in &session.output {
        // What the reader typed for the program, set apart from what it
        // printed.
        let color = match cat.as_str() {
            "stderr" => theme::danger(),
            "stdin" => theme::accent(),
            _ => theme::fg(),
        };
        // In the code's font, so a program's columns line up, and wrapped:
        // a long line was cut at the column's edge.
        out_rows.push(output_text(txt.trim_end_matches('\n'), color));
    }
    // Ended without a word: said, where an empty pane read as Clew's
    // failure as much as the program's.
    if session.output.is_empty() && session.status == DebugStatus::Terminated {
        // Stopped by the reader: said so, not as if it ran to its end.
        out_rows.push(
            text(if app.debug.stopped_by_reader {
                tr!("Stopped before the program printed anything.")
            } else {
                tr!("The program printed nothing.")
            })
            .size(ts::SMALL)
            .color(theme::dim())
            .into(),
        );
    }

    // Watch — expressions re-evaluated each stop, with an add box + remove.
    let mut watch_rows: Vec<Element<'_, Message>> =
        vec![super::explain_view::section_label(tr!("WATCH"))];
    watch_rows.push(
        text_input(tr!("Add Watch…"), &app.debug.watch_input)
            .style(theme::input)
            .on_input(|v| Message::Debug(DebugMsg::WatchInput(v)))
            .on_submit(Message::Debug(DebugMsg::WatchAdd))
            .size(ts::SMALL)
            .padding(3)
            .into(),
    );
    for expr in &app.debug.watches {
        let val = session
            .watches
            .iter()
            .find(|(e, _)| e == expr)
            .map(|(_, v)| v.clone())
            .unwrap_or_else(|| "…".into());
        // The expression takes at most a little over half the room, cut
        // with an ellipsis past it, so " = " and the value always show: a
        // long one pushed its value out of the column, and was itself cut
        // mid-letter.
        // In the code's face, as the variables beside them are.
        let w = |s: &str, font| super::steady::width_of(s, ts::SMALL, font);
        let room =
            (watch_room - super::chrome::REMOVE_SIDE - 4.0 - w(" = ", crate::fonts::UI)).max(0.0);
        let shown_expr =
            super::steady::cut(expr, room.mul_add(0.55, 0.0), ts::SMALL, crate::fonts::CODE);
        let shown_val = super::steady::cut(
            &val,
            (room - w(&shown_expr, crate::fonts::CODE)).max(0.0),
            ts::SMALL,
            crate::fonts::CODE,
        );
        // Cut, it is whole where the pointer rests — whatever its length:
        // counted by letters, a short value cut to "Dec…" had no tip.
        let whole = (shown_expr != *expr || shown_val != val).then(|| {
            let val: String = val.chars().take(600).collect();
            format!("{expr} = {val}")
        });
        let val = shown_val;
        let line: Element<'_, Message> = row![
            // By identity (the expression): an index into the list drawn
            // here can name another watch once the list changes. Said
            // with the watch it takes out.
            super::heard::about(expr, || super::chrome::remove_button(
                tr!("Remove"),
                Message::Debug(DebugMsg::WatchRemoveExpr(expr.clone())),
            )),
            text(shown_expr)
                .size(ts::SMALL)
                .font(crate::fonts::CODE)
                .color(theme::accent())
                .wrapping(Wrapping::None),
            text(" = ").size(ts::SMALL).color(theme::dim()),
            text(val)
                .size(ts::SMALL)
                .font(crate::fonts::CODE)
                .color(theme::fg())
                .wrapping(Wrapping::None),
        ]
        .spacing(2)
        .align_y(iced::Center)
        .into();
        watch_rows.push(match whole {
            Some(whole) => {
                super::toolbar::tip_wrapped(line, whole, iced::widget::tooltip::Position::Top)
            }
            None => line,
        });
    }

    // Voice's pill floats over the panel's foot at its right, where the
    // output is: while it shows, the output's column ends above it, so no
    // line runs under it — scrolled to its end alone, the lines on their
    // way there did. The same column either way, its foot empty while the
    // pill is not there: as one thing or the other, the output's scroll was
    // a new widget's as it came and went, back at its top.
    let foot: Element<'_, Message> = if super::askfloat::pill_shown(app) {
        super::askfloat::pill_foot()
    } else {
        space().height(0).into()
    };
    // Its heading over the lines, not among them: kept at their end, the
    // lines took it out of sight as soon as they overflowed, while the
    // other columns kept theirs.
    let heading = container(super::explain_view::section_label(tr!("OUTPUT"))).padding(Padding {
        top: 4.0,
        right: 6.0,
        bottom: 0.0,
        left: 6.0,
    });
    // The program's input, while it runs and reads one: typed here, sent
    // as a line with Return.
    let input: Option<Element<'_, Message>> =
        (session.takes_input && session.status != DebugStatus::Terminated).then(|| {
            let said = tr!("Input for the Program");
            container(
                text_input(said, &app.debug.program_input)
                    .style(theme::input)
                    .on_input(|v| Message::Debug(DebugMsg::ProgramInput(v)))
                    .on_submit(Message::Debug(DebugMsg::ProgramInputSent))
                    .font(crate::fonts::CODE)
                    .size(ts::SMALL)
                    .padding(4),
            )
            .padding([2, 6])
            .into()
        });
    let output: Element<'_, Message> = column![heading, output_col(out_rows)]
        .push(input)
        .push(foot)
        .height(Fill)
        .into();
    let panels = if output_only {
        row![output]
    } else {
        row![
            container(debug_col(stack_rows)).width(Length::FillPortion(2)),
            container(debug_col(var_rows)).width(Length::FillPortion(vars_portion)),
            container(debug_col(watch_rows)).width(Length::FillPortion(watch_portion)),
            container(output).width(Length::FillPortion(if quiet { 2 } else { 6 })),
        ]
    }
    .spacing(6)
    .padding(Padding {
        right: cols_reach,
        ..Padding::ZERO
    })
    .height(Fill);

    // The note on what ran, on a line of its own where the header's row
    // had no room for it whole.
    // Kept clear of the Ask card as the header is: it comes here when the
    // header is short of room, the card open as often as not.
    let note_line: Option<Element<'_, Message>> = ran_note.filter(|_| !note_inline).map(|said| {
        container(
            text(said)
                .size(ts::SMALL)
                .color(theme::dim())
                .wrapping(Wrapping::WordOrGlyph),
        )
        .padding(Padding {
            right: reach,
            ..Padding::ZERO
        })
        .into()
    });
    container(
        column![header]
            .push(note_line)
            .push(panels)
            .spacing(6)
            .padding([8.0, DEBUG_PANEL_PAD_X]),
    )
    .width(Fill)
    .height(Fill)
    .style(theme::on_sheet)
    .into()
}

/// The debug panel's padding at its sides.
const DEBUG_PANEL_PAD_X: f32 = 12.0;

/// How wide [`hover_eval_control`] is where it is shown: its box, the gap
/// and its words; nothing where it is not.
fn hover_eval_w(app: &App) -> f32 {
    let ended = app
        .debug
        .session
        .as_ref()
        .is_none_or(|s| s.status == crate::DebugStatus::Terminated);
    if app.debug.hover_safe || ended || app.debug.no_debug {
        return 0.0;
    }
    14.0 + 6.0 + super::steady::width_of(tr!("Evaluate on Hover"), ts::SMALL, crate::fonts::UI)
}

/// The least room the debug header's note on what ran is cut to: with
/// less, what is left of it says nothing ("pricin…") and it is not shown.
const RAN_NOTE_MIN_W: f32 = 120.0;

/// How wide [`trace_control`] is: its count, and Walk this run with its
/// spark.
fn trace_control_w(_app: &App) -> f32 {
    super::steady::width_of(tr!("Walk This Run"), ts::SMALL, crate::fonts::UI) + 16.0 + 18.0
}

/// How many stops the run's trace holds, said where Walk this run's tip
/// is: what the walk would be made of. On the header's row by itself,
/// "4 stops traced" asked what it was for.
pub(crate) fn trace_count(app: &App) -> String {
    let n = app.debug.trace.len();
    if n == 0 {
        return tr!("No stops traced").to_string();
    }
    if app.debug.trace_cut {
        trn!(
            "1 stop traced (cut short)",
            "{n} stops traced (cut short)",
            n
        )
    } else {
        trn!("1 stop traced", "{n} stops traced", n)
    }
}

/// Walk this run: the run's trace — every stop it made, where and on what
/// stack — told as a walkthrough of the path the program took. How many
/// stops it would tell is in its tip; with none yet it is faded, its tip
/// saying so, in the same place, so nothing moves when the first comes.
pub(crate) fn trace_control(app: &App) -> Element<'_, Message> {
    let any = !app.debug.trace.is_empty();
    let mut face = button(super::toolbar::ai_words_one_line(
        tr!("Walk This Run"),
        ts::SMALL,
        if any { theme::accent() } else { theme::dim() },
    ))
    .style(theme::toolbar_button)
    .padding([2, 8]);
    if any {
        face = face.on_press(super::heard::said(
            tr!("Walk This Run"),
            Message::Walk(WalkMsg::GenerateTrace),
        ));
    }
    super::toolbar::tip_at(
        face,
        trace_count(app),
        None,
        iced::widget::tooltip::Position::Top,
    )
}

/// Whether hovering a name while paused evaluates it (see
/// `dap::hover_eval_allowed`). An adapter that promised side-effect-free
/// hovers needs no switch, and nothing is shown. For any other adapter an
/// evaluation may run the program's own code, so it is a checkbox the
/// reader has to tick, with the risk named beside it.
pub(crate) fn hover_eval_control(app: &App) -> Element<'_, Message> {
    // Promised safe, or over: nothing to choose.
    let ended = app
        .debug
        .session
        .as_ref()
        .is_none_or(|s| s.status == crate::DebugStatus::Terminated);
    // A plain run has no debugger to ask: nothing is evaluated.
    if app.debug.hover_safe || ended || app.debug.no_debug {
        return space().into();
    }
    // The risk in the tooltip every control's is drawn in.
    super::toolbar::tip_wrapped(
        super::jump::mark(
            iced::widget::checkbox(app.debug_hover_eval)
                .style(theme::check)
                .label(tr!("Evaluate on Hover"))
                .on_toggle(|_| Message::Debug(DebugMsg::ToggleHoverEval))
                .size(14)
                .text_size(ts::SMALL)
                .spacing(6),
            Message::Debug(DebugMsg::ToggleHoverEval),
        ),
        tr!("May run the program's own code.").to_string(),
        tooltip::Position::Bottom,
    )
}

/// A dim note row in a lazily-expanded tree, after the rows of the node it
/// is about: what the tree's size cap left out ("… and 12 more"), as a list
/// cut short ends. Without it a node cut short reads as if it had no more
/// callers; in orange over the rows it had shown, it read as a fault.
fn tree_note_row<'a>(depth: usize, note: String) -> Element<'a, Message> {
    container(
        text(note)
            .size(ts::SMALL)
            .color(theme::dim())
            .wrapping(Wrapping::None),
    )
    .height(Length::Fixed(super::sidebar::TREE_ROW_H))
    .align_y(iced::Center)
    .padding(Padding {
        top: 0.0,
        right: 4.0,
        bottom: 0.0,
        // The note sits where the node's children's names start.
        left: tree_name_x(depth),
    })
    .width(Fill)
    .into()
}

/// What the symbol index left out of the open project (its file / size caps),
/// or `None` when it is complete. (A note from a project since left went with
/// that project's session.)
pub(crate) fn index_cap_note(app: &App) -> Option<&str> {
    app.proj.index_cap_note.as_deref()
}

/// The "Ask clew" bottom panel: a scrollable multi-turn Q&A over a question box.
/// Answers are grounded in retrieved code, cite it with jump links, and list
/// their retrieved sources as clickable chips.
/// The Ask conversation, filling the floating Ask window (`ui::askfloat`),
/// which is `height` tall: the pinned approval card, the turns, and the
/// compose area. The window's header names it and holds Clear.
pub(crate) fn ask_panel(app: &App, height: f32) -> Element<'_, Message> {
    ask_panel_in(app, height, false)
}

/// Room the Ask card keeps, when it fits its height to the conversation,
/// for what is not the conversation: its header and the voice line under
/// it, the input row, and the padding and spacing around them.
const CARD_CHROME: f32 = 180.0;
/// The gap over a pinned approval card, where the count of those waiting
/// after it shows.
const COUNT_SLOT_H: f32 = 14.0;
/// An approval's buttons: their height, and the gap between what is in it.
const APPROVE_BUTTON_H: f32 = 30.0;
const APPROVE_GAP: f32 = 12.0;
/// Size of what an approval says it does, under its question.
const APPROVE_DETAIL_SIZE: f32 = ts::BODY;
/// Size of the "Spoken" over a question said rather than typed, and of its
/// microphone.
const SAID_SIZE: f32 = ts::SMALL;
/// Widest the question's bubble grows, of the conversation's text column:
/// the design's 82%.
const BUBBLE_SHARE: f32 = 0.82;

/// The width of the conversation's text column: the card's, inside its
/// 1 px edge, less the 16 either side.
fn conversation_width(app: &App) -> f32 {
    crate::ui::askfloat::ask_place(app).map_or(ASK_CARD_W, |p| p.width) - 2.0 - 32.0
}
/// Room for each of the composer's optional rows (the pinned code, an ACP
/// agent's settings) over the input.
const COMPOSER_ROW_ROOM: f32 = 36.0;

/// [`ask_panel`], fitted to its conversation: as tall as what is in it, up
/// to a card `height` tall, rather than always that tall — the floating
/// card, which hangs under the chat field and grows as the conversation
/// does.
pub(crate) fn ask_panel_fitted(app: &App, height: f32) -> Element<'_, Message> {
    ask_panel_in(app, height, true)
}

fn ask_panel_in(app: &App, height: f32, fit: bool) -> Element<'_, Message> {
    // Every part of the panel keeps its place in the column, there or not
    // (an empty `space()`, not one of no height, which a column leaves out):
    // iced pairs widget state with widgets by position, and one coming or
    // going handed the conversation's scroll, or the input's focus, to
    // another widget.
    let header: Element<'_, Message> = space().into();

    let mut convo: Vec<Element<'_, Message>> = Vec::new();
    // Which of them reach out into the card's padding: rows of buttons
    // whose words line up with the text over them, the room their wash
    // has before the words out to the left.
    let mut reach_out: Vec<usize> = Vec::new();
    if app.proj.ask_turns.is_empty() && !app.proj.asking {
        // An empty conversation shows what to ask, not a paragraph about
        // asking: the box below says what it is for, and "Add to Ask" is in
        // the code's own context menu. Nothing is said of what answers
        // draw on before a question is asked ("Answers draw on the open
        // file. To ask about the whole project, run …" stood here): one
        // that cannot be answered says why, where it was asked.
        // While voice listens: what can be said, and what comes of it.
        if app.voice.is_listening() {
            convo.push(
                text(tr!("Try Saying"))
                    .size(ts::CAPTION)
                    .color(theme::dim())
                    .into(),
            );
            for (say, does) in crate::ui::askfloat::try_saying(app) {
                convo.push(
                    row![
                        // Wrapped, not run under its result: an example
                        // in some languages is longer than its row.
                        text(say)
                            .size(ts::SMALL)
                            .color(theme::fg())
                            .width(Fill)
                            .wrapping(Wrapping::WordOrGlyph),
                        container(text(does).size(ts::CAPTION).color(theme::fg_muted()))
                            .padding([2, 8])
                            .style(theme::chip),
                    ]
                    .spacing(8)
                    .align_y(iced::Center)
                    .into(),
                );
            }
        }
        // Context-aware starter questions — click one to ask it.
        let suggestions = app.suggested_questions();
        let coming = app.suggestions_coming();
        // Questions about a codebase, with none open: not offered.
        if app.proj.project.is_some()
            && (!suggestions.is_empty() || coming)
            && !app.voice.is_listening()
        {
            // A question asked at a click is an answer paid for: marked so,
            // as every control that spends is, and said where the pointer
            // rests — they looked like plain links.
            convo.push(super::toolbar::ai_words(
                tr!("Try Asking"),
                ts::CAPTION,
                theme::dim(),
            ));
            let chips: Vec<Element<'_, Message>> = suggestions
                .into_iter()
                .map(|q| {
                    super::toolbar::tip_at(
                        button(question_text(&q))
                            .style(theme::list_row(false))
                            .padding([3.0, CONVO_REACH])
                            .on_press(super::heard::said_with(
                                || strip_backticks(&q),
                                Message::Ask(AskMsg::Suggested(q.clone())),
                            )),
                        // Above it: under it, the tip covered the chips
                        // that wrapped beneath, the other choices.
                        tr!("Ask This with AI (One Answer)"),
                        None,
                        iced::widget::tooltip::Position::Top,
                    )
                })
                .collect();
            let offered = chips.len();
            // Their words under "Try Asking", not a button's padding in from
            // it: the wash out in the card's padding.
            if !chips.is_empty() {
                reach_out.push(convo.len());
                convo.push(
                    Row::with_children(chips)
                        .spacing(QUESTION_GAP)
                        .wrap()
                        .into(),
                );
            }
            // On their way: the lines they will stand on, a quiet bar on
            // each. The busy mark stood there alone — two arrows going
            // round under "Try Asking", which read as a button to press,
            // and the card grew under the pointer as the questions landed.
            if coming {
                let lines = crate::app::suggest::SHOWN.saturating_sub(offered).max(1);
                convo.push(questions_coming(lines, conversation_width(app)));
            }
        }
    }
    // The question's bubble grows to the design's 82% of the column it is
    // in: the card's, or the margin's.
    let bubble_max = BUBBLE_SHARE * conversation_width(app);
    // Why the last question could not be asked, where it was — the status
    // line said it alone, and the card seemed to ignore the question.
    // With no folder open, said from the first: the card opened blank, and
    // said so only once a question was sent.
    let why_now: Option<String> = app.proj.ask_notice.clone().or_else(|| {
        app.proj
            .project
            .is_none()
            .then(|| tr_noop!("Open a folder to ask about its code").to_string())
    });
    let notice: Option<Element<'_, Message>> = why_now.as_ref().map(|why| {
        // With the way to what it asks for: a folder to open, the
        // embedding endpoint to set — said as plain words, they led
        // nowhere.
        let way = if app.proj.project.is_none() {
            Some((
                tr!("Open Folder…"),
                Message::Project(ProjectMsg::OpenFolderPressed),
            ))
        } else if app.proj.ask_notice_embeddings {
            Some((
                tr!("Settings"),
                Message::Settings(SettingsMsg::OpenAt(
                    crate::app::state::SettingsPage::Embeddings,
                )),
            ))
        } else {
            None
        };
        let mut said = row![
            glyph::icon(Glyph::Info, theme::warning(), 14.0),
            text(crate::i18n::message(why))
                .size(ts::SMALL)
                .color(theme::fg_muted())
                .width(Fill)
                .wrapping(Wrapping::WordOrGlyph),
        ]
        .spacing(8)
        .align_y(iced::Center);
        if let Some((label, msg)) = way {
            said = said.push(
                button(text(label).size(ts::SMALL).color(theme::accent()))
                    .style(theme::toolbar_button)
                    .padding([2, 8])
                    .on_press(super::heard::said(label, msg)),
            );
        }
        said.into()
    });
    for (n, turn) in app.proj.ask_turns.iter().enumerate() {
        // A question said rather than typed is marked so, over it (with
        // the design's 4 between them; a typed one has neither).
        let mut asked = Column::new()
            .spacing(4)
            .align_x(iced::alignment::Horizontal::Right);
        if turn.spoken {
            asked = asked.push(
                row![
                    glyph::icon(Glyph::Mic, theme::dim(), SAID_SIZE),
                    ts::set_in(
                        text(tr!("Spoken")).color(theme::dim()),
                        ts::INTER.normal(SAID_SIZE),
                        ts::INTER,
                        SAID_SIZE,
                    ),
                ]
                .spacing(5)
                .align_y(iced::Center),
            );
        }
        convo.push(
            container(
                asked.push(
                    // Its code marks as the reader's quotation marks: a
                    // suggested question showed "What calls `cents`?".
                    container(
                        text(crate::i18n::quoted(&turn.question).into_owned())
                            .size(ts::BASE)
                            .line_height(1.5)
                            .color(theme::fg()),
                    )
                    .padding([9, 12])
                    // As wide as its words up to the design's 82% of the
                    // text column; a question that runs on to a second
                    // line takes all of that, its lines ragged inside it,
                    // as the design sets it.
                    .width(
                        if super::sheet::text_width(&turn.question, ts::BASE, crate::fonts::UI)
                            > bubble_max - 24.0
                        {
                            Length::Fixed(bubble_max)
                        } else {
                            Length::Shrink
                        },
                    )
                    .max_width(bubble_max)
                    .style(theme::bubble),
                ),
            )
            .width(Fill)
            .align_x(iced::alignment::Horizontal::Right)
            .into(),
        );
        if let Some(agent) = &turn.extras.agent {
            convo.push(
                text(tr!("Asked {agent}", agent = agent))
                    .size(ts::CAPTION)
                    .color(theme::dim())
                    .into(),
            );
        }
        // An ACP agent's plan, as it last sent it.
        if !turn.extras.plan.is_empty() {
            let lines: Vec<Element<'_, Message>> = turn
                .extras
                .plan
                .iter()
                .map(|entry| {
                    let (mark, color) = match entry.status.as_str() {
                        "completed" => ("☑", theme::dim()),
                        "in_progress" => ("◐", theme::fg()),
                        _ => ("☐", theme::fg_muted()),
                    };
                    text(format!("{mark} {}", entry.content))
                        .size(ts::SMALL)
                        .color(color)
                        .into()
                })
                .collect();
            convo.push(Column::with_children(lines).spacing(2).into());
        }
        // Agent exploration: one chip per tool call, clickable when the step
        // touched a code location (jump to the first ref).
        if !turn.steps.is_empty() {
            let root = app.proj.project.as_ref().map(|p| p.root.clone());
            let chips: Vec<Element<'_, Message>> = turn
                .steps
                .iter()
                .map(|s| agent_step_chip(s, root.as_deref()))
                .collect();
            convo.push(Column::with_children(chips).spacing(2).into());
        }
        // Tool calls waiting for the user's say-so are asked under the
        // conversation, one at a time, the card in view there.
        if turn.streaming && !turn.extras.thought.trim().is_empty() {
            let thought = turn.extras.thought.trim();
            let tail: String = {
                let n = thought.chars().count();
                thought.chars().skip(n.saturating_sub(280)).collect()
            };
            convo.push(
                text(format!(
                    "💭 {}{tail}",
                    if tail.len() < thought.len() {
                        "…"
                    } else {
                        ""
                    }
                ))
                .size(ts::SMALL)
                .color(theme::dim())
                .into(),
            );
        }
        if turn.streaming && !turn.extras.approvals.is_empty() && !turn.answer.is_empty() {
            // Paused on a question to the user: what it said so far, drawn
            // as an answer is (`App::settle_waiting_answers`).
            convo.extend(super::explain_view::render_answer(app, &turn.answer));
        } else if turn.streaming {
            // Live answer: the mark of work under way until the first
            // token; then what has settled drawn as it will stay, and the
            // block being written as it will look, a cursor at its end — or,
            // one too long for that, as its plain words, in the answer's own
            // size and leading.
            if turn.answer_md.trim().is_empty() {
                // As tall as the answer's first line, which takes its
                // place. Waiting on the reader's say-so, nothing is at
                // work and nothing turns: the card asking them is under
                // the conversation. ("Thinking…", "Exploring…" and
                // "Waiting for your answer…" stood here; the steps over
                // it and that card say as much.)
                if turn.extras.approvals.is_empty() {
                    convo.push(answer_coming());
                }
            } else {
                convo.extend(super::explain_view::render_answer(app, &turn.answer));
                convo.extend(super::explain_view::render_answer(app, &turn.writing));
                if turn.writing.is_empty() {
                    let writing = turn.answer_md.get(turn.settled..).unwrap_or("").trim();
                    convo.push(
                        text(format!("{writing}{}", crate::richmd::CARET))
                            .size(theme::PROSE_SIZE)
                            .line_height(1.6)
                            .color(theme::fg())
                            .into(),
                    );
                }
            }
        } else {
            convo.extend(super::explain_view::render_answer(app, &turn.answer));
        }
        // Failed: a way to ask the same again, where it failed — the reason
        // stood alone, and the question had to be typed again.
        if turn.extras.failed && !turn.streaming {
            let again = super::toolbar::tip_at(
                button(super::toolbar::ai_words(
                    tr!("Try Again"),
                    ts::SMALL,
                    theme::accent(),
                ))
                .style(theme::toolbar_button)
                .padding([2, 8])
                .on_press(super::heard::said(
                    tr!("Try Again"),
                    Message::Ask(AskMsg::AskAgain(n)),
                )),
                tr!("Ask the Same Question Again"),
                None,
                iced::widget::tooltip::Position::Top,
            );
            // And the way to the setting it is about, where it is about
            // one: its words said "check the base URL in Settings".
            convo.push(match turn.extras.fix {
                Some(field) => row![again, super::panes::settings_fix_button(field)]
                    .spacing(6)
                    .align_y(iced::Center)
                    .into(),
                None => again,
            });
        }
        // What grounded the answer, under it once it is whole: they stood
        // under half an answer, the reader's eye drawn from the words. None
        // for an answer that never came; under one that failed part-way,
        // what grounded the part that came.
        let never_came = matches!(
            turn.extras.ended,
            Some((crate::app::model::TurnEnd::Failed { .. }, _))
        );
        if !turn.sources.is_empty() && !turn.streaming && !never_came {
            convo.push(
                text(tr!("Sources"))
                    .size(ts::CAPTION)
                    .color(theme::dim())
                    .into(),
            );
            let chips: Vec<Element<'_, Message>> =
                turn.sources.iter().map(|(n, _)| source_chip(n)).collect();
            convo.push(Row::with_children(chips).spacing(4).wrap().into());
        }
        // What the answer used, and cost, under it once it is whole: the
        // spend seen where it was spent.
        if !turn.streaming
            && let Some(cost) = app.answer_cost(turn.stream)
        {
            convo.push(text(cost).size(ts::CAPTION).color(theme::dim()).into());
        }
    }
    if let Some(notice) = notice {
        convo.push(notice);
    }
    // Retrieval phase (before the answer turn exists): the same mark, as
    // the answer's own wait is shown — and one of them, not this under a
    // turn that already shows its own.
    if app.proj.asking && !app.proj.ask_turns.last().is_some_and(|t| t.streaming) {
        convo.push(answer_coming());
    }
    // Laid out from the card's padding less [`CONVO_REACH`]: everything set
    // in by that, but what reaches out into it.
    let convo = convo.into_iter().enumerate().map(|(i, part)| {
        if reach_out.contains(&i) {
            part
        } else {
            container(part)
                .padding(iced::padding::left(CONVO_REACH))
                .into()
        }
    });
    // To the card's own edge, its bar there, the card's room between the
    // bar and what is said: in line with the answers' end, the bar lay
    // over the last letters of their lines.
    let conversation = scrollable(
        Column::with_children(convo)
            .spacing(14)
            .width(Fill)
            .padding(iced::padding::right(ASK_CARD_PAD)),
    )
    .id(ask_scroll_id())
    .direction(thin_scroll())
    .style(theme::overlay_scrollbar)
    .height(if fit { Length::Shrink } else { Fill });
    // Fitted, the conversation is as tall as it is, up to what leaves the
    // composer its room: laid out before it, it would otherwise take all of
    // the card's height and push the input out of it.
    let extra_rows = [!app.proj.ask_pins.is_empty(), app.ask_agent.is_some()]
        .into_iter()
        .filter(|&row| row)
        .count() as f32;
    // An approval pinned under it: as tall as it is laid out across the
    // card, and the place for the count over it.
    let approval_room = match app.first_approval() {
        Some((_, approval)) if fit => {
            let width = crate::ui::askfloat::ask_place(app).map_or(ASK_CARD_W, |p| p.width);
            let head = (height * 0.5 - 60.0).max(40.0);
            COUNT_SLOT_H + approval_card_height(approval, width - 32.0, head)
        }
        _ => 0.0,
    };
    let conversation = container(conversation).max_height(if fit {
        (height - CARD_CHROME - COMPOSER_ROW_ROOM * extra_rows - approval_room).max(40.0)
    } else {
        f32::INFINITY
    });
    // Fitted, the card would grow with what arrives above an approval and
    // move its answers down: while one is asked, the conversation keeps the
    // height it had, and what arrives scrolls in it.
    let conversation = super::held::held(conversation, fit && app.first_approval().is_some());
    // The tool call waiting for the user's say-so, pinned under the
    // conversation, over the composer: drawn in it, a card moved down as its
    // turn grew above it — a step, a plan entry, each scrolling the panel —
    // its Allow with it, to under the pointer. Here the conversation grows
    // in its own scroll while it is asked, and the card stays put. Its Allow
    // counts once it has been within reach long enough to be read
    // (`App::may_allow`), and looks the same before
    // (`App::looks_ready`); the cards are answered in turn.
    let pinned: Element<'_, Message> = match app.first_approval() {
        Some((turn, approval)) => {
            let asked = app.asked(crate::app::model::Question::Approval {
                stream: turn.stream,
                key: approval.key,
            });
            let more = app
                .proj
                .ask_turns
                .iter()
                .filter(|t| t.streaming)
                .map(|t| t.extras.approvals.len())
                .sum::<usize>()
                - 1;
            // About half the panel at most, the input kept in view: a card
            // whose arguments run longer scrolls them, above its answers.
            let head = (height * 0.5 - 60.0).max(40.0);
            let page = match &app.asking.answers_page {
                Some((crate::app::model::Question::Approval { stream, key }, page))
                    if *stream == turn.stream && *key == approval.key =>
                {
                    *page
                }
                _ => 0,
            };
            let card = approval_card(turn.stream, approval, asked, head, page);
            // The count goes over it, out of what scrolls, in a place of its
            // own that is there with no count to show — the gap over the
            // card — so one more coming moves nothing of it.
            let count: Element<'_, Message> = if more > 0 {
                text(trn!(
                    "1 more waiting after this one",
                    "{n} more waiting after this one",
                    more
                ))
                .size(ts::CAPTION)
                .line_height(ts::normal_line(ts::CAPTION))
                .color(theme::dim())
                .into()
            } else {
                space().into()
            };
            column![
                container(count)
                    .height(Length::Fixed(COUNT_SLOT_H))
                    .align_y(iced::alignment::Vertical::Center),
                card
            ]
            .into()
        }
        None => space().into(),
    };

    // Compose area: the pinned-selection chips (each a clickable jump + remove)
    // above the input row. Chips persist across turns and wrap when there are
    // several.
    let mut compose: Vec<Element<'_, Message>> = Vec::new();
    if !app.proj.ask_pins.is_empty() {
        let chips: Vec<Element<'_, Message>> = app
            .proj
            .ask_pins
            .iter()
            .map(|pin| {
                // By identity: removing one chip shifts every index after it.
                let key = pin.key();
                // A chip as the card's others are, its file marked by the
                // file's glyph (an emoji drew in whatever colours the
                // system's font gave it), and the × every row's one thing
                // is taken out by, set to the chip's edge.
                container(
                    row![
                        button(
                            row![
                                glyph::icon(Glyph::File, theme::accent(), 11.0),
                                text(format!("{}:{}", pin.rel, pin.line))
                                    .size(ts::SMALL)
                                    .color(theme::accent()),
                            ]
                            .spacing(4)
                            .align_y(iced::Center),
                        )
                        .style(theme::toolbar_button)
                        .padding([0, 2])
                        .on_press(super::heard::said_with(
                            || format!("{} {}", pin.rel, pin.line),
                            Message::Ask(AskMsg::PinGoto(key)),
                        )),
                        super::heard::about(&pin.rel, || super::chrome::remove_button(
                            tr!("Remove"),
                            Message::Ask(AskMsg::Unpin(key)),
                        )),
                    ]
                    .spacing(2)
                    .align_y(iced::Center),
                )
                .padding(Padding {
                    top: 2.0,
                    right: 2.0,
                    bottom: 2.0,
                    left: 4.0,
                })
                .style(theme::chip)
                .into()
            })
            .collect();
        compose.push(compose_slot(Some(
            Row::with_children(chips).spacing(4).wrap().into(),
        )));
    } else {
        compose.push(compose_slot(None));
    }
    let placeholder = match app
        .ask_agent
        .as_deref()
        .and_then(|n| app.acp_agents.iter().find(|a| a.name == n))
    {
        Some(agent) => tr!(
            "Ask {agent} About This Codebase…",
            agent = crate::app::integrations::acp_label(agent)
        ),
        // Once there is a conversation, what is typed is a reply. (How to
        // talk instead is the microphone's own tooltip's to say.)
        // Clew reading aloud, or the microphone open: what it says, and
        // what is said, go where this would be typed — and it can still be
        // typed.
        None if app.voice.speech.is_speaking() => tr!("Speaking…").to_string(),
        None if app.voice.is_listening() => tr!("Listening…").to_string(),
        None if !app.proj.ask_turns.is_empty() => tr!("Reply…").to_string(),
        // No codebase open to say "this" of.
        None if app.proj.project.is_none() => tr!("Ask About a Codebase…").to_string(),
        None => tr!("Ask About This Codebase…").to_string(),
    };
    // The question, in lines that wrap and grow — to a few, then it
    // scrolls: one line that scrolled sideways hid the start of a long
    // question as it was typed. Enter asks it; Shift+Enter starts a line.
    // One line is as tall as the round buttons beside it.
    let line_h = ts::INTER.normal(ts::READING);
    let pad_y = ((ROUND_BUTTON - line_h) / 2.0).max(0.0);
    let input: Element<'_, Message> = iced::widget::text_editor(&app.proj.ask_editor)
        .id(ask_input_id())
        .placeholder(placeholder.clone())
        .on_action(|a| Message::Ask(AskMsg::Edit(a)))
        .key_binding(|press| {
            use iced::keyboard::{Key, key::Named};
            use iced::widget::text_editor::{Binding, Status};
            // Only while the field holds the keys: the editor is asked of
            // every key the window gets, and took every Enter as a
            // question asked — a menu's row pressed with it too, which then
            // did nothing.
            if matches!(press.key.as_ref(), Key::Named(Named::Enter))
                && !press.modifiers.shift()
                && matches!(press.status, Status::Focused { .. })
            {
                return Some(Binding::Custom(Message::Ask(AskMsg::Submit)));
            }
            Binding::from_key_press(press)
        })
        .font(crate::fonts::in_control(crate::fonts::UI))
        .size(ts::READING)
        .line_height(iced::widget::text::LineHeight::Absolute(line_h.into()))
        .wrapping(Wrapping::WordOrGlyph)
        .padding(Padding {
            top: pad_y,
            right: ts::FIELD_INSET,
            bottom: pad_y,
            left: ts::FIELD_INSET,
        })
        .height(Length::Shrink)
        .max_height(line_h * COMPOSER_LINES + 2.0 * pad_y)
        .style(theme::bare_editor)
        .into();
    let input = input;
    // The send button is the composer's primary action, a round button in
    // the accent — and the one way to stop an answer coming in: while one
    // is, with nothing typed, it stops it (any answer — an agent turn, a
    // server chat stream, a local retrieval stream); with something typed,
    // it queues that, to be asked when the answer is done. A Stop of its
    // own beside the field said the same thing in another place.
    let streaming = app.ask_stream_active();
    let typed = !app.proj.ask_input.trim().is_empty();
    let (send_glyph, send_tip, send_msg) = if streaming && !typed {
        (Glyph::Stop, tr!("Stop"), Message::Ask(AskMsg::Stop))
    } else if streaming {
        (
            Glyph::Send,
            tr!("Queue it to be asked when this answer is done"),
            Message::Ask(AskMsg::Submit),
        )
    } else {
        (Glyph::Send, tr!("Ask"), Message::Ask(AskMsg::Submit))
    };
    let send_tint = crate::theme::active().on_accent;
    let round = |glyph: Glyph, tint: iced::Color| {
        button(
            container(glyph::icon(glyph, tint, 15.0))
                .width(Fill)
                .height(Fill)
                .align_x(iced::Center)
                .align_y(iced::Center),
        )
        .padding(0)
        .width(Length::Fixed(ROUND_BUTTON))
        .height(Length::Fixed(ROUND_BUTTON))
    };
    // Nothing typed and nothing to stop: nothing to send, and the button
    // says so (it stood lit and pressable over an empty field).
    // With no folder open there is nothing to ask of: not lit for a
    // question that only repeats the notice to open one.
    let typed = typed && app.proj.project.is_some();
    let send_tip = if app.proj.project.is_none() {
        tr!("Open a folder to ask about its code")
    } else {
        send_tip
    };
    let ask_btn = round(send_glyph, send_tint)
        .style(theme::round_button(true))
        .on_press_maybe((streaming || typed).then(|| {
            super::heard::said(
                if streaming && !typed {
                    send_tip
                } else {
                    tr!("Send")
                },
                send_msg,
            )
        }));
    let ask_btn = super::toolbar::tip_at(ask_btn, send_tip, None, tooltip::Position::Top);
    // Or say it: the microphone, in the composer beside what is typed —
    // lit while it is on ([`super::askfloat::voice_lit`]), in the accent
    // while it waits for "Hey, Clew".
    let talk = super::toolbar::tip_at(
        round(Glyph::Mic, super::askfloat::talk_tint(app, theme::fg()))
            .style(theme::round_button(false))
            .on_press(super::heard::named_only(
                tr!("Talk"),
                Message::Voice(crate::VoiceMsg::Toggle),
            )),
        super::askfloat::talk_tip(app),
        Some(app.keymap.chord(crate::keymap::Action::Voice).caps()),
        tooltip::Position::Top,
    );
    // The ACP session's own settings (its mode, its model…), when it has any.
    let acp_active = app
        .proj
        .acp
        .as_ref()
        .filter(|l| app.ask_agent.as_deref() == Some(l.name.as_str()));
    if let Some(link) = acp_active.filter(|l| !l.options.is_empty()) {
        let pickers: Vec<Element<'_, Message>> = link
            .options
            .iter()
            .map(|option| {
                let choices: Vec<OptionChoice> = option
                    .choices
                    .iter()
                    .map(|(value, name)| OptionChoice {
                        value: value.clone(),
                        label: name.clone(),
                    })
                    .collect();
                let selected = choices.iter().find(|c| c.value == option.current).cloned();
                let id = option.id.clone();
                row![
                    text(format!("{}:", option.name))
                        .size(ts::CAPTION)
                        .color(theme::dim()),
                    ask_picker(
                        app,
                        super::picker::picker(choices, selected, move |c: OptionChoice| {
                            Message::Ask(AskMsg::AcpOption {
                                option: id.clone(),
                                value: c.value,
                            })
                        })
                        .label(option.name.clone())
                        .text_size(ts::CAPTION)
                        .padding([2, 6]),
                    ),
                ]
                .spacing(4)
                .align_y(iced::Center)
                .into()
            })
            .collect();
        compose.push(compose_slot(Some(
            Row::with_children(pickers).spacing(10).wrap().into(),
        )));
    } else {
        compose.push(compose_slot(None));
    }
    // Who answers: clew's own agent, or an ACP agent the user configured —
    // in a place of its own, there or not, as the rows above: the input
    // after it keeps its state (`compose_slot`).
    let mut agent: Element<'_, Message> = space().into();
    if !app.acp_agents.is_empty() {
        let mut choices = vec![AgentChoice {
            name: None,
            label: "Clew".into(),
        }];
        choices.extend(app.acp_agents.iter().map(|a| AgentChoice {
            name: Some(a.name.clone()),
            label: crate::app::integrations::acp_label(a),
        }));
        let selected = choices
            .iter()
            .find(|c| c.name == app.ask_agent)
            .cloned()
            .or_else(|| choices.first().cloned());
        agent = container(ask_picker(
            app,
            super::picker::picker(choices, selected, |c: AgentChoice| {
                Message::Ask(AskMsg::PickAgent(c.name))
            })
            .label(tr!("Agent"))
            .text_size(ts::SMALL)
            .padding([6, 8]),
        ))
        .padding(iced::Padding::default().right(6))
        .into();
    }
    let talk = super::askfloat::voice_lit(app, ROUND_BUTTON, 15.0).unwrap_or(talk);
    // How loud what the microphone hears is, or what Clew says, beside the
    // button that stops it: the field stays to type in.
    let meter: Element<'_, Message> = match super::askfloat::voice_meter(app) {
        Some(meter) => container(meter)
            .height(Length::Fixed(ROUND_BUTTON))
            .align_y(iced::Center)
            .into(),
        None => space().into(),
    };
    // A command heard that waits for a yes, over the field.
    compose.push(compose_slot(super::askfloat::voice_confirm(app)));
    // What is queued, over the field, in a place of its own (`compose_slot`):
    // each question to be asked once the answer coming in is done, with a
    // way to ask it now — the answer stopped for it — and to take it back.
    compose.push(compose_slot((!app.proj.ask_queue.is_empty()).then(|| {
        // After a Stop the queue waits to be sent by hand: "Paused", which
        // says so — "Held" did not.
        let state = if app.proj.ask_queue_held {
            tr!("Paused")
        } else {
            tr!("Queued")
        };
        Column::with_children(
            app.proj
                .ask_queue
                .iter()
                .enumerate()
                .map(|(at, (question, _))| {
                    row![
                        text(state).size(ts::SMALL).color(theme::dim()),
                        container(
                            text(question.lines().next().unwrap_or_default().to_string())
                                .size(ts::SMALL)
                                .color(theme::fg_muted())
                                .wrapping(Wrapping::None),
                        )
                        .width(Fill)
                        .clip(true),
                        button(text(tr!("Send Now")).size(ts::SMALL))
                            .style(theme::toolbar_button)
                            .padding([2, 8])
                            .on_press(super::heard::said(
                                tr!("Send Now"),
                                Message::Ask(AskMsg::SendQueuedNow(at)),
                            )),
                        super::chrome::remove_button(
                            tr!("Remove from the Queue"),
                            Message::Ask(AskMsg::DropQueued(at)),
                        ),
                    ]
                    .spacing(8)
                    .align_y(iced::Center)
                    .into()
                }),
        )
        .spacing(2)
        .into()
    })));
    // The composer, under a rule across the card: the question as it is
    // typed, the microphone and send — or stop.
    // The buttons at the foot of a question of several lines, by its last.
    let compose_row = row![input, meter, talk, ask_btn]
        .spacing(8)
        .align_y(iced::Bottom);
    compose.push(row![agent, compose_row].align_y(iced::Bottom).into());

    let height = if fit { Length::Shrink } else { Fill };
    container(column![
        // No spacing of the column's own: the header and the pinned card
        // are empty places most of the time, and would each add a gap.
        // The conversation from [`CONVO_REACH`] inside the card's 16, for
        // what reaches out into it; the rest set in by as much.
        column![container(header).padding(iced::padding::right(ASK_CARD_PAD))]
            .push(conversation)
            .push(container(pinned).padding(Padding {
                left: CONVO_REACH,
                right: ASK_CARD_PAD,
                ..Padding::ZERO
            }))
            .padding(Padding {
                left: ASK_CARD_PAD - CONVO_REACH,
                right: 0.0,
                ..Padding::new(ASK_CARD_PAD)
            })
            .height(height),
        hairline(),
        container(Column::with_children(compose)).padding(COMPOSER_PAD),
    ])
    .width(Fill)
    .height(height)
    .into()
}

/// How far a suggested question's button reaches out into the Ask card's
/// padding: its own padding either side, so that its words line up with
/// the text over it.
const CONVO_REACH: f32 = 8.0;
/// The room the Ask card keeps round its conversation.
const ASK_CARD_PAD: f32 = 16.0;

/// Side of the composer's round buttons (the microphone, send).
pub(crate) const ROUND_BUTTON: f32 = 30.0;
/// The most lines the question's field grows to before it scrolls.
const COMPOSER_LINES: f32 = 6.0;
/// Padding around the composer's row: a little more room at its start,
/// where the question begins.
pub(crate) const COMPOSER_PAD: Padding = Padding {
    top: 10.0,
    right: 10.0,
    bottom: 10.0,
    left: 14.0,
};

/// Most answers of each kind (allowing, declining) an approval card shows
/// at once.
pub(crate) const MAX_SHOWN_ANSWERS: usize = 3;

/// The answers of `options` an approval card shows on its `page` (counted
/// round), and how many pages there are: the `page`th [`MAX_SHOWN_ANSWERS`]
/// allowing ones and as many declining ones, in the agent's order — and,
/// past the declining ones, the first of them again: a way to decline on
/// every page.
pub(crate) fn shown_answers(
    options: &[crate::app::model::ApprovalOption],
    page: usize,
) -> (Vec<&crate::app::model::ApprovalOption>, usize) {
    let of_kind = |allows: bool| -> Vec<usize> {
        (0..options.len())
            .filter(|&i| options[i].allows == allows)
            .collect()
    };
    let (allowing, declining) = (of_kind(true), of_kind(false));
    let pages = allowing
        .len()
        .max(declining.len())
        .div_ceil(MAX_SHOWN_ANSWERS)
        .max(1);
    let page = page % pages;
    let on_page = |of: &[usize]| -> Vec<usize> {
        of.iter()
            .skip(page * MAX_SHOWN_ANSWERS)
            .take(MAX_SHOWN_ANSWERS)
            .copied()
            .collect()
    };
    let mut shown = on_page(&allowing);
    match on_page(&declining) {
        none if none.is_empty() => shown.extend(declining.first()),
        some => shown.extend(some),
    }
    shown.sort_unstable();
    (shown.into_iter().map(|i| &options[i]).collect(), pages)
}

/// A picker of the Ask panel, drawn afresh — its menu closed — while what
/// is over the panel takes every press (a modal, the context menu): a menu
/// left open under one could not be closed from it, and an open menu holds
/// back every question (`ui::placed::watch_overlays`), that modal's too.
fn ask_picker<'a>(app: &App, picker: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    let covered = crate::ui::active_overlay(app).is_some_and(|o| o.holds_keys());
    crate::ui::fresh::fresh(u64::from(covered), picker)
}

/// A row of the Ask panel's compose area that may be there or not, in a
/// place of its own either way: iced pairs widget state with widgets by
/// position, and a row coming or going above the input handed its focus and
/// cursor to another widget. An empty `space()`, not one of no height, which
/// a column leaves out; the gap below a row is its own, so an absent one
/// takes no room.
fn compose_slot(row: Option<Element<'_, Message>>) -> Element<'_, Message> {
    match row {
        Some(row) => container(row)
            .padding(iced::Padding::default().bottom(4))
            .into(),
        None => space().into(),
    }
}

/// One value of an ACP session setting, as its picker lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct OptionChoice {
    value: String,
    label: String,
}

impl std::fmt::Display for OptionChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

/// Who answers the Ask panel, as its picker lists them.
#[derive(Debug, Clone, PartialEq, Eq)]
struct AgentChoice {
    /// The ACP agent's name; `None` for clew's own.
    name: Option<String>,
    label: String,
}

impl std::fmt::Display for AgentChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

/// A tool call waiting for the user: who asks for what, the arguments, and
/// the answers on offer, those on `page` (counted round; see
/// [`shown_answers`]) — those that let it run only when `ready`. Who asks
/// and the arguments scroll, no taller than `head`; the answers stay below
/// them, where they are: scrolled with them, an Allow out of view while its
/// delay ran came up under the pointer enabled.
pub(crate) fn approval_card<'a>(
    stream: u64,
    approval: &crate::app::model::Approval,
    asked: impl Into<crate::ui::placed::Asked>,
    head: f32,
    page: usize,
) -> Element<'a, Message> {
    let asked = asked.into();
    let ready = asked.ready;
    // A few of each kind at a time, in the agent's order, the rest a page
    // further: an agent's list of answers is its own to make as long as it
    // likes, and answers running over more rows than the card can show
    // could not be reached. A way to decline is always among them.
    let (shown, pages) = shown_answers(&approval.options, page);
    let page = page % pages;
    let mut buttons: Vec<Element<'a, Message>> = shown
        .into_iter()
        .map(|option| {
            let answer = Message::Ask(AskMsg::Approve {
                stream,
                key: approval.key,
                option: option.id.clone(),
            });
            // The design's 30 px buttons, the one that allows a little wider.
            let shown = button(
                container(text(option.label.clone()).size(ts::BODY).font(
                    crate::fonts::in_control(if option.allows {
                        crate::fonts::UI_SEMIBOLD
                    } else {
                        crate::fonts::UI_MEDIUM
                    }),
                ))
                .height(Fill)
                .align_y(iced::Center),
            )
            .style(if option.allows {
                theme::primary_button
            } else {
                theme::toolbar_button
            })
            .height(Length::Fixed(APPROVE_BUTTON_H))
            .padding([0.0, if option.allows { 12.0 } else { 10.0 }])
            // "Yes" allows this call, "no" declines it — never one that
            // answers every such call from now on, which is pressed by its
            // own words ("Always allow…") alone. What allows waits until it
            // may be pressed, what is said for it with it — drawn all the
            // while as a button to press (`Press::on_press_held`).
            .on_press_held(asked.lit, {
                let ready = ready || !option.allows;
                if option.always && option.allows {
                    super::heard::said_when(ready, &option.label, answer)
                } else if option.always {
                    // "Always reject": declines, at once.
                    Some(super::heard::said(&option.label, answer))
                } else {
                    super::heard::answer_when(
                        ready,
                        &option.label,
                        if option.allows {
                            super::heard::Answer::Yes
                        } else {
                            super::heard::Answer::No
                        },
                        answer,
                    )
                }
            });
            if option.allows {
                crate::ui::fresh::allow(ready, shown)
            } else {
                shown.into()
            }
        })
        .collect();
    use crate::app::model::ApprovalKey;
    // What asks: a command of the window's that costs something, a tool of
    // an MCP server, or the ACP agent itself. A tool's detail is its
    // arguments, set as code; the others say it in words.
    let (glyph, code) = match approval.key {
        ApprovalKey::Window { .. } => (Glyph::Play, false),
        ApprovalKey::Mcp { .. } => (Glyph::Plug, true),
        ApprovalKey::Acp { .. } => (Glyph::Ask, true),
    };
    let glyph = approval.mark.unwrap_or(glyph);
    let mut asks = column![
        text(approval.title.clone())
            .size(ts::BASE)
            .line_height(ts::normal_line(ts::BASE))
            .font(crate::fonts::UI_SEMIBOLD)
            .color(theme::fg())
    ]
    .spacing(2);
    if !approval.detail.is_empty() {
        asks = asks.push(
            text(approval.detail.clone())
                .size(APPROVE_DETAIL_SIZE)
                .line_height(ts::normal_line(APPROVE_DETAIL_SIZE))
                .font(if code {
                    crate::fonts::CODE
                } else {
                    crate::fonts::UI
                })
                .color(theme::fg_muted()),
        );
    }
    // All of it can be read: long arguments scroll, across the card.
    let asks = container(
        scrollable(asks)
            .width(Fill)
            .direction(thin_scroll())
            .style(theme::overlay_scrollbar),
    )
    .max_height(head);
    // The rest of its answers, a page on: the card counts its delay anew
    // for them (`App::on_answers_page`), and its buttons are drawn anew.
    if pages > 1 {
        buttons.push(
            button(
                text(tr!(
                    "More Answers ({page}/{pages})",
                    page = page + 1,
                    pages = pages
                ))
                .size(ts::SMALL),
            )
            .style(theme::toolbar_button)
            .padding([3, 10])
            .on_press(super::heard::said(
                tr!("More Answers"),
                Message::Ask(AskMsg::AnswersPage {
                    stream,
                    key: approval.key,
                    page: (page + 1) % pages,
                }),
            ))
            .into(),
        );
    }
    // A yes and a no sit beside the question; more answers than that, a
    // row under it.
    let beside = buttons.len() <= 2;
    let answers = crate::ui::fresh::fresh(
        page as u64,
        Row::with_children(buttons).spacing(APPROVE_GAP).wrap(),
    );
    let mark = container(glyph::icon(glyph, theme::accent(), 18.0)).padding([2, 0]);
    let body: Element<'a, Message> = if beside {
        row![mark, container(asks).width(Fill), answers]
            .spacing(12)
            .align_y(iced::Center)
            .into()
    } else {
        column![
            row![mark, container(asks).width(Fill)]
                .spacing(12)
                .align_y(iced::Center),
            answers
        ]
        .spacing(10)
        .into()
    };
    // Fresh for each card: one that comes up where another was answered is
    // not handed a press held on that one's buttons, nor where it was
    // scrolled to (`fresh`).
    // Where its answers are (`placed`).
    crate::ui::placed::placed(
        &asked,
        crate::ui::fresh::fresh_for(
            &(stream, approval.key),
            // The design's padding, inside the border drawn over its edge.
            container(body)
                .padding(Padding {
                    top: 13.0,
                    right: 13.0,
                    bottom: 13.0,
                    left: 15.0,
                })
                .width(Fill)
                .style(theme::approve_card),
        ),
    )
}

/// About how tall [`approval_card`] is laid out `width` wide, its words at
/// most `head` tall: measured, so that a card fitted to its conversation
/// gives the conversation over it what is left, and no more. A little over
/// rather than under: under, the input below it would be cut off.
fn approval_card_height(approval: &crate::app::model::Approval, width: f32, head: f32) -> f32 {
    use crate::app::model::ApprovalKey;
    use crate::ui::sheet::{text_height, text_width};
    let (shown, pages) = shown_answers(&approval.options, 0);
    let count = shown.len() + usize::from(pages > 1);
    let beside = count <= 2;
    let answers: f32 = shown
        .iter()
        .map(|o| {
            if o.allows {
                text_width(
                    &o.label,
                    ts::BODY,
                    crate::fonts::in_control(crate::fonts::UI_SEMIBOLD),
                ) + 24.0
            } else {
                text_width(
                    &o.label,
                    ts::BODY,
                    crate::fonts::in_control(crate::fonts::UI_MEDIUM),
                ) + 20.0
            }
        })
        .sum::<f32>()
        + APPROVE_GAP * count.saturating_sub(1) as f32;
    // Its padding, the mark and the gaps beside the words, its answers
    // when they sit beside them.
    let words =
        width - 28.0 - 18.0 - APPROVE_GAP - if beside { answers + APPROVE_GAP } else { 0.0 };
    let code = !matches!(approval.key, ApprovalKey::Window { .. });
    let mut asks = text_height(&approval.title, ts::BASE, crate::fonts::UI_SEMIBOLD, words);
    if !approval.detail.is_empty() {
        let font = if code {
            crate::fonts::CODE
        } else {
            crate::fonts::UI
        };
        asks += 2.0 + text_height(&approval.detail, APPROVE_DETAIL_SIZE, font, words);
    }
    let asks = asks.min(head);
    let button = APPROVE_BUTTON_H;
    let body = if beside {
        asks.max(button)
    } else {
        asks + 10.0 + button
    };
    body + 26.0 + 4.0
}

/// One agent exploration step as a chip: a tool glyph + its one-line title.
/// Clickable when the step touched code (jumps to the first ref).
/// Height of one step of an agent's turn.
const STEP_ROW_H: f32 = 28.0;
/// The design's gap between what a step's row holds: its mark, its
/// words, its code.
const STEP_GAP: f32 = 9.0;
/// Size of what a step was done to, as code: the words' own size, as code
/// beside words is set elsewhere.
const STEP_CODE_SIZE: f32 = ts::BODY;

/// A step's title as the reader takes it in: what was done, in words, then
/// what it was done to, as code — `read src/lib.rs:1-50` reads "Read
/// `src/lib.rs:1-50`", and a title in words marks its code with backticks
/// ("Went to `on_watch_batch`"). A title of another shape is shown as it is.
fn step_title<'a>(title: &str) -> Element<'a, Message> {
    // Each centred in the step's row as the design centres it.
    let word = |s: &str| -> Element<'a, Message> {
        ts::set_in(
            text(s.to_string())
                .color(theme::fg_muted())
                .wrapping(Wrapping::None),
            STEP_ROW_H,
            ts::INTER,
            ts::BODY,
        )
    };
    let code = |s: &str| -> Element<'a, Message> {
        ts::set_in(
            text(s.to_string())
                .font(crate::fonts::CODE)
                .color(theme::fg())
                .wrapping(Wrapping::None),
            STEP_ROW_H,
            ts::MONO,
            STEP_CODE_SIZE,
        )
    };
    // Words with their code in backticks: every other part is code.
    if title.matches('`').count() >= 2 {
        let parts = title
            .split('`')
            .enumerate()
            .filter(|(_, part)| !part.trim().is_empty())
            .map(|(i, part)| {
                if i % 2 == 1 {
                    code(part)
                } else {
                    word(part.trim())
                }
            });
        return Row::with_children(parts)
            .spacing(STEP_GAP)
            .align_y(iced::Center)
            .into();
    }
    let verb = title.split_once(' ').filter(|(verb, rest)| {
        !verb.is_empty() && !rest.trim().is_empty() && verb.chars().all(|c| c.is_ascii_lowercase())
    });
    match verb {
        Some((verb, rest)) => {
            let mut said = verb.to_string();
            said[..1].make_ascii_uppercase();
            // The server's verbs, in the reader's language where known.
            let said = if crate::miscellaneous::extern_text::STEP_VERBS.contains(&said.as_str()) {
                crate::i18n::lookup(&said).to_string()
            } else {
                said
            };
            row![word(&said), code(rest.trim())]
                .spacing(STEP_GAP)
                .align_y(iced::Center)
                .into()
        }
        None => word(title),
    }
}

fn agent_step_chip<'a>(
    step: &crate::app::model::AgentStep,
    root: Option<&std::path::Path>,
) -> Element<'a, Message> {
    use crate::app::model::StepState;
    // Its state, as the mark that leads it: ticked when done.
    let (mark, tint) = match step.state {
        StepState::Done => (Glyph::Check, theme::success()),
        StepState::Running => (Glyph::More, theme::fg_muted()),
        StepState::Waiting => (Glyph::Pause, theme::warning()),
        StepState::Failed => (Glyph::Close, theme::danger()),
    };
    // `join` discards the root for an absolute argument, so a ref that is not
    // a plain in-project rel would make this chip open somewhere else entirely.
    // No current producer can emit one — the LSP-backed branch drops targets
    // whose path does not strip the project root (they are stdlib or dependency
    // sources, shown as text with no chip), and every other tool `confine`s the
    // rel it was given — so this is the lexical backstop for that invariant,
    // not a live escape. A ref that fails it leaves the chip unclickable.
    //
    // The leading `./` is stripped first because the two predicates on this
    // path disagree about it: the server's `confine` permits `Component::CurDir`
    // and so runs the tool and answers, while `safe_rel` requires every
    // component to be `Normal`. A tool arm stores the model's raw argument as
    // the ref, so `./src/lib.rs` reached here and was refused — a working jump
    // turned into a dead chip. `resolve_project_link` already normalizes the
    // same way for the same reason.
    let target = root.and_then(|root| {
        step.refs
            .first()
            .map(|(rel, line)| (rel.trim_start_matches("./"), line))
            .filter(|(rel, _)| clew_core::statefile::safe_rel(rel))
            .map(|(rel, line)| (root.join(rel), *line))
    });
    let clickable = target.is_some();
    let show: Element<'a, Message> = if clickable {
        ts::set_in(
            text(tr!("Show")).color(theme::accent()),
            STEP_ROW_H,
            ts::INTER,
            ts::SMALL,
        )
    } else {
        space().into()
    };
    let mut chip = button(
        row![
            glyph::icon(mark, tint, 14.0),
            container(step_title(&step.title)).width(Fill).clip(true),
            show,
        ]
        .spacing(STEP_GAP)
        .height(Fill)
        .align_y(iced::Center),
    )
    .style(theme::menu_row)
    .width(Fill)
    .height(Length::Fixed(STEP_ROW_H))
    // Its mark and words in line with the answer under it, as the design
    // has them.
    .padding(0);
    if let Some((abs, line)) = target {
        chip = chip.on_press(Message::Editor(EditorMsg::OpenAbs {
            abs,
            line,
            push: true,
        }));
    }
    chip.into()
}

/// A tree view's head (Imports, Call hierarchy, Value flow): what the tree
/// is of — `root`, with where it is (`detail`) — pressed to go to it when
/// `open` says how, the view's `controls` at its other end, and under them
/// the `switch` between its directions. The tree's root no longer stands
/// again as its first row: "loans.py src/library/services" was said twice,
/// one under the other. Its words at the sidebar's line for words, its
/// switch and controls at its line for boxes; cut with an ellipsis in the
/// room the panel (`sidebar_w` wide) leaves them, as its rows' are — a long
/// name's place ran on under the controls, cut mid-letter. While the tree
/// is being made (`busy`), the mark of work under way after its words:
/// "tracing…" stood in the detail's place, and "Building call hierarchy…"
/// as a row of small print under the head. How many the tree lists
/// (`tally`) stands at the head's other end, under what stands beside the
/// view's search and where the Progress view's count ends — whole, or not
/// at all where the name leaves it no room: beside the name, with nothing
/// after it, "14 places" read as the name's last words.
#[allow(clippy::too_many_arguments)]
fn tree_head<'a>(
    sidebar_w: f32,
    root: &'a str,
    detail: Option<String>,
    tally: Option<String>,
    busy: bool,
    open: Option<Message>,
    controls: Vec<Element<'a, Message>>,
    switch: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    use super::sidebar::{SIDE_PAD, SIDE_TEXT_X};
    // Its words at the line for words: the button's own padding takes it
    // from the line for boxes.
    let pad = SIDE_TEXT_X - SIDE_PAD;
    let room = (sidebar_w
        - 2.0 * SIDE_PAD
        - 2.0 * pad
        - controls.len() as f32 * (TREE_CONTROL + TREE_GAP)
        - if busy {
            super::meter::WORKING + TREE_HEAD_GAP
        } else {
            0.0
        })
    .max(0.0);
    let name_font = crate::fonts::UI_MEDIUM;
    let shown = super::steady::cut(root, room, ts::BASE, name_font);
    let mut left = room - super::steady::width_of(&shown, ts::BASE, name_font) - TREE_HEAD_GAP;
    // Its count, where all of it fits clear of the name.
    let tally = tally.filter(|tally| {
        let needs = super::steady::width_of(tally, ts::SMALL, crate::fonts::UI)
            + TREE_TALLY_END
            + TREE_HEAD_GAP;
        let fits = left >= needs;
        if fits {
            left -= needs;
        }
        fits
    });
    let mut face = row![
        text(shown)
            .size(ts::BASE)
            .font(name_font)
            .color(theme::fg())
            .wrapping(Wrapping::None),
    ]
    .spacing(TREE_HEAD_GAP)
    .align_y(iced::Center);
    // Where it is, only where there is room for some of it to be read.
    if let Some(detail) = detail.filter(|_| left >= 24.0) {
        face = face.push(
            text(super::steady::cut(
                &detail,
                left,
                ts::SMALL,
                crate::fonts::UI,
            ))
            .size(ts::SMALL)
            .color(theme::dim())
            .wrapping(Wrapping::None),
        );
    }
    if busy {
        // Once it has lasted: a tree read again in a moment lit the mark
        // and put it out.
        face = face.push(super::late::working("tree"));
    }
    let name: Element<'a, Message> = match open {
        Some(msg) => button(face)
            .style(theme::list_row(false))
            .padding([3.0, pad])
            .on_press(super::heard::said(root, msg))
            .into(),
        None => container(face).padding([3.0, pad]).into(),
    };
    let mut top = row![container(name).clip(true).width(Fill)]
        .spacing(TREE_GAP)
        .align_y(iced::Center);
    if let Some(tally) = tally {
        top = top.push(
            container(
                text(tally)
                    .size(ts::SMALL)
                    .color(theme::dim())
                    .wrapping(Wrapping::None),
            )
            .padding(iced::padding::right(pad + TREE_TALLY_END)),
        );
    }
    let top = top.extend(controls);
    let mut head = column![top].spacing(8);
    if let Some(switch) = switch {
        head = head.push(switch);
    }
    container(head)
        .padding(Padding {
            top: 0.0,
            right: SIDE_PAD,
            bottom: 8.0,
            left: SIDE_PAD,
        })
        .width(Fill)
        .into()
}

/// The room between a tree head's name, where it is and its busy mark, and
/// the side of one of its controls.
const TREE_HEAD_GAP: f32 = 6.0;
const TREE_CONTROL: f32 = 24.0;
/// How far inside the sidebar's line for words a tree head's count ends:
/// where the mark of what stands beside the view's search ends over it,
/// and the Progress view's count (`sidebar::progress_line`).
const TREE_TALLY_END: f32 = 4.0;

/// Where a tree row's name begins, `depth` levels under the root, from its
/// band's edge: the band's own padding, the levels above it, the arrow's
/// column and the room after it. A note about a row's children starts
/// where their names do.
fn tree_name_x(depth: usize) -> f32 {
    TREE_ROW_PAD + depth as f32 * TREE_INDENT + super::sidebar::CHEVRON_W + TREE_GAP
}

/// A tree row's padding inside its band, one level's indent, and the room
/// between its parts.
const TREE_ROW_PAD: f32 = 4.0;
const TREE_INDENT: f32 = 12.0;
const TREE_GAP: f32 = 4.0;

/// One row of a tree view, as the Files view's are: a band as tall as
/// theirs at the sidebar's line for boxes, its arrow (or the room for one),
/// its name in the tree's size and where it is, dimmer, beside it — the
/// whole band pressed to go there when `press` says how, and lit (`here`)
/// while the reader is there, as the Files view lights the file being
/// read. They were 18 high, their words a size smaller than the Files
/// view's, and pressed only on the words; a column before each name said
/// "fn" on every row of a tree of functions.
#[allow(clippy::too_many_arguments)]
fn tree_band<'a>(
    sidebar_w: f32,
    depth: usize,
    arrow: Element<'a, Message>,
    name: String,
    detail: String,
    dim: bool,
    here: bool,
    press: Option<Message>,
) -> Element<'a, Message> {
    // What the band has for its words, past its indent and arrow: the name
    // first, where it is with what is left — each cut with an ellipsis,
    // where they ran on under the panel's edge mid-word.
    let room = (sidebar_w
        - 2.0 * super::sidebar::SIDE_PAD
        - tree_name_x(depth)
        - TREE_ROW_PAD
        - SCROLLBAR_W)
        .max(0.0);
    let font = crate::fonts::UI;
    let shown = super::steady::cut(&name, room, ts::BASE, font);
    let left = room - super::steady::width_of(&shown, ts::BASE, font) - 6.0;
    // Where it is, only where there is room for some of it to be read.
    let detail = if left >= 24.0 {
        super::steady::cut(&detail, left, ts::SMALL, font)
    } else {
        String::new()
    };
    // Its indent as the line's own margin: a part of the line, it took the
    // line's gap after it once it had a width — a first level 16 in, the
    // rest 12 each, and a note about the root's rows 4 past their names.
    let face = row![
        arrow,
        row![
            text(shown)
                .size(ts::BASE)
                .color(if dim { theme::dim() } else { theme::fg() })
                .wrapping(Wrapping::None),
            text(detail)
                .size(ts::SMALL)
                .color(theme::dim())
                .wrapping(Wrapping::None),
        ]
        .spacing(6)
        .align_y(iced::Center),
        space().width(Fill),
    ]
    .spacing(TREE_GAP)
    .padding(iced::padding::left(depth as f32 * TREE_INDENT))
    .align_y(iced::Center);
    let face = container(face)
        .clip(true)
        .height(Fill)
        .align_y(iced::Center);
    match press {
        Some(msg) => button(face)
            .style(theme::list_row(here))
            .width(Fill)
            .height(Length::Fixed(super::sidebar::TREE_ROW_H))
            .padding([0.0, TREE_ROW_PAD])
            .on_press(super::heard::row(move || name.clone(), msg))
            .into(),
        None => container(face)
            .width(Fill)
            .height(Length::Fixed(super::sidebar::TREE_ROW_H))
            .padding([0.0, TREE_ROW_PAD])
            .into(),
    }
}

/// What stands in a tree row's arrow column when it has no arrow: `glyph`,
/// small and dim, named `name` where the pointer rests — a row that
/// repeats one above it, a package from outside the project.
fn tree_mark<'a>(glyph: Glyph, name: &'a str) -> Element<'a, Message> {
    super::toolbar::tip_at(
        container(glyph::icon(glyph, theme::dim(), TREE_MARK))
            .width(super::sidebar::CHEVRON_W)
            .align_x(iced::Center),
        name,
        None,
        tooltip::Position::Top,
    )
}

/// A row whose rows are being asked for: the mark of work under way in its
/// arrow's place. An "…" in the accent stood there.
fn tree_waiting<'a>() -> Element<'a, Message> {
    container(super::meter::spinning(
        Glyph::Refresh,
        theme::accent(),
        TREE_MARK,
    ))
    .width(super::sidebar::CHEVRON_W)
    .align_x(iced::Center)
    .into()
}

/// A mark in a tree row's arrow column.
const TREE_MARK: f32 = 11.0;

/// What a tree view says in its middle, under its head, when what it is of
/// has nothing to list: the view's own icon over `title`. A line of small
/// print ("No callers found") stood at the top; the Imports view stood
/// empty.
fn tree_none<'a>(glyph: Glyph, title: &str) -> Element<'a, Message> {
    container(empty_state(glyph, title, "", None))
        .width(Fill)
        .height(Fill)
        .into()
}

/// A tree view's rows, at the sidebar's line for boxes as the Files
/// view's are: they ran from edge to edge.
fn tree_rows<'a>(rows: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    tree_rows_at(rows, None)
}

/// [`tree_rows`], named (`id`) where the list is brought back to its top.
fn tree_rows_at<'a>(
    rows: Vec<Element<'a, Message>>,
    id: Option<iced::widget::Id>,
) -> Element<'a, Message> {
    let mut list = scrollable(
        Column::with_children(rows)
            .spacing(super::sidebar::TREE_ROW_GAP)
            .width(Fill)
            .padding(Padding {
                top: 0.0,
                right: super::sidebar::SIDE_PAD,
                bottom: 8.0,
                left: super::sidebar::SIDE_PAD,
            }),
    )
    .direction(thin_scroll())
    .style(theme::overlay_scrollbar)
    .height(Fill);
    if let Some(id) = id {
        list = list.id(id);
    }
    list.into()
}

/// Expand every node of a tree — faded while nothing on screen can be
/// opened (`able`): pressed over a tree of leaves, it did nothing.
fn expand_all<'a>(msg: Message, able: bool) -> Element<'a, Message> {
    if able {
        return super::toolbar::icon_action(Glyph::ExpandAll, tr!("Expand All"), Some(msg));
    }
    let mark = glyph::icon_faded(
        Glyph::ExpandAll,
        theme::fg_muted(),
        15.0,
        super::toolbar::DISABLED_OPACITY,
    );
    super::toolbar::tip_at(
        button(container(mark).center(Fill))
            .style(theme::icon_button(false))
            .padding(0)
            .width(TREE_CONTROL)
            .height(TREE_CONTROL),
        tr!("Expand All"),
        None,
        tooltip::Position::Bottom,
    )
}

/// A note under a tree's header: what the tree cannot show by itself, as a
/// quiet row — its glyph, what it says, and, when there is more to it, a
/// chevron that shows that under it (`about`, while `open`).
fn tree_note<'a>(
    glyph: Glyph,
    label: String,
    open: bool,
    toggle: Option<Message>,
    about: impl FnOnce() -> Element<'a, Message>,
) -> Element<'a, Message> {
    let face = row![
        glyph::icon(glyph, theme::fg_muted(), 12.0),
        text(label.clone())
            .size(ts::SMALL)
            .color(theme::fg())
            .wrapping(Wrapping::None),
        space().width(Fill),
    ]
    .spacing(6)
    .align_y(iced::Center);
    let note: Element<'a, Message> = match toggle {
        Some(toggle) => button(face.push(glyph::icon(
            if open {
                Glyph::ChevronDown
            } else {
                Glyph::ChevronRight
            },
            theme::dim(),
            10.0,
        )))
        .style(theme::list_row(false))
        .padding([3, 6])
        .width(Fill)
        .on_press(super::heard::said(&label, toggle))
        .into(),
        None => container(face).padding([3, 6]).width(Fill).into(),
    };
    let mut col = Column::new().push(note);
    if open {
        // Under the label: its text, and the text of the links in it, start
        // where the label's does (a link's own padding is the last 4).
        col = col.push(
            container(about())
                .padding(Padding {
                    top: 0.0,
                    right: 0.0,
                    bottom: 4.0,
                    left: NOTE_TEXT_X - 4.0,
                })
                .width(Fill),
        );
    }
    container(col)
        .padding(Padding {
            top: 2.0,
            right: 6.0,
            bottom: 0.0,
            left: 4.0,
        })
        .width(Fill)
        .into()
}

/// Where a [`tree_note`]'s label starts, past its glyph: what is shown
/// under it starts there too.
const NOTE_TEXT_X: f32 = 24.0;

/// A line of what a [`tree_note`] shows under it that is not a link: set
/// in by a link's padding, so its text starts where the links' text does,
/// and its end where the note's chevron ends.
fn note_line<'a>(line: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(line)
        .padding(Padding {
            top: 0.0,
            right: 6.0,
            bottom: 0.0,
            left: 4.0,
        })
        .width(Fill)
        .into()
}

/// What [`tree_note`] shows under it, in a column that scrolls once it is
/// taller than `max` — the tree below keeps its room.
fn note_list<'a>(rows: Vec<Element<'a, Message>>, max: f32) -> Element<'a, Message> {
    container(
        scrollable(Column::with_children(rows).spacing(2).width(Fill))
            .direction(thin_scroll())
            .style(theme::overlay_scrollbar)
            .height(Length::Shrink),
    )
    .max_height(max)
    .width(Fill)
    .into()
}

/// The import cycle the file the tree is of (`focus`) is in, as a note
/// under the Imports tab's header: how many files it shares it with, and —
/// opened — those files, each opened by a press. A cycle is files that
/// import one another, directly or through others (a strongly connected
/// part of the graph: a file is in one at most). Most languages allow it —
/// Rust among them, where a module's use of its own enclosing module is no
/// part of one (`imports::EdgeKind::Enclosing`) — so it is said as what it
/// is, never as a warning; the project's every cycle is the import graph's.
fn import_cycles_note<'a>(app: &'a App, focus: &'a std::path::Path) -> Element<'a, Message> {
    use crate::app::message::ImportNote;
    let Some(cycle) = app
        .proj
        .import_cycles
        .iter()
        .find(|c| c.iter().any(|f| f == focus))
    else {
        return slot();
    };
    let others = cycle.len().saturating_sub(1);
    let open = app.proj.import_notes_open.contains(&ImportNote::Cycles);
    let label = trn!(
        "In an import cycle with 1 other file",
        "In an import cycle with {n} other files",
        others
    );
    tree_note(
        Glyph::Refresh,
        label,
        open,
        Some(Message::Graph(GraphMsg::ToggleImportNote(
            ImportNote::Cycles,
        ))),
        move || {
            // The cycle's files, a list set apart by commas: they import one
            // another in no order a line of arrows could honestly draw.
            let mut files: Vec<Element<'a, Message>> = Vec::new();
            for (i, f) in cycle.iter().enumerate() {
                if i > 0 {
                    files.push(text(",").size(ts::SMALL).color(theme::dim()).into());
                }
                files.push(cycle_file(app, f, f == focus));
            }
            let files = Row::with_children(files)
                .spacing(1)
                .align_y(iced::Center)
                .wrap()
                .vertical_spacing(1)
                .into();
            note_list(vec![files], 180.0)
        },
    )
}

/// One file of an import cycle: its name, opening it — the one the tree
/// is of in the medium weight, and every one's path in the project said on
/// hover (two `mod.rs` of a cycle are told apart there).
fn cycle_file<'a>(app: &App, file: &std::path::Path, focus: bool) -> Element<'a, Message> {
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let face = button(
        text(name.clone())
            .size(ts::SMALL)
            .font(if focus {
                crate::fonts::UI_MEDIUM
            } else {
                crate::fonts::UI
            })
            .color(if focus {
                theme::fg_bright()
            } else {
                theme::accent()
            })
            .wrapping(Wrapping::None),
    )
    .style(theme::list_row(false))
    .padding([1, 4])
    .on_press(super::heard::said(
        &name,
        Message::Editor(EditorMsg::OpenAbs {
            abs: file.to_path_buf(),
            line: None,
            push: true,
        }),
    ));
    super::toolbar::tip_at(face, app.rel_of(file), None, tooltip::Position::Bottom)
}

/// The files the symbol index left out, as a note under the Imports tab's
/// header: how many and why — and, opened, each by its path, with its size.
/// Their imports are not in this tree. (A file the index left out because
/// the project has more than it takes is counted, not listed: there can be
/// tens of thousands.)
fn index_left_out_note(app: &App) -> Element<'_, Message> {
    use crate::app::message::ImportNote;
    let Some(note) = index_cap_note(app) else {
        return slot();
    };
    let files = &app.proj.index_too_large;
    let open = !files.is_empty() && app.proj.import_notes_open.contains(&ImportNote::LeftOut);
    tree_note(
        Glyph::Info,
        note.to_string(),
        open,
        (!files.is_empty()).then_some(Message::Graph(GraphMsg::ToggleImportNote(
            ImportNote::LeftOut,
        ))),
        move || {
            let rows = files
                .iter()
                .map(|(rel, size)| {
                    note_line(
                        row![
                            text(rel.as_str())
                                .size(ts::SMALL)
                                .color(theme::fg())
                                .wrapping(Wrapping::None),
                            space().width(Fill),
                            text(super::explain_view::human_size(*size))
                                .size(ts::CAPTION)
                                .color(theme::dim())
                                .wrapping(Wrapping::None),
                        ]
                        .spacing(8)
                        .align_y(iced::Center),
                    )
                })
                .collect();
            note_list(rows, 140.0)
        },
    )
}

/// The Value Flow view: a search of its places at its head, where its
/// sibling views have theirs, and beside it what clears the view; under
/// them the name asked about, then every place it stands under what that
/// line does with it (declared, assigned, parameter, passed to, returned,
/// branched on, member access, read), each opening its line; a `Passed` row
/// unfolds into the callee's parameter and ITS places. With something
/// typed, the places whose line or file holds it; how many places there
/// are at the end of the name's line. (The name stood at the view's top, a
/// bin at its end and no search under either; and a list cut
/// at its cap said so in a sentence over its first row — "Showing the first
/// 400 of 460 occurrences" — where every other list says it at its end.)
pub(crate) fn flow_tab(app: &App) -> Element<'_, Message> {
    use super::sidebar::{
        SIDE_PAD, SIDE_TEXT_X, beside_search, record_empty, search_box, search_row, search_words,
    };
    // Its rows counted from 1, as voice picks them.
    super::heard::list();
    let flow = app.proj.flow.as_ref();
    // No project: no name of it to follow.
    if flow.is_none() && app.proj.project.is_none() {
        return empty_state(Glyph::Flow, tr!("No Value Flow"), "", None);
    }
    let search = search_row(
        search_box(
            tr!("Search Places"),
            &app.proj.flow_query,
            Some(super::flow_search_id()),
            |query| Message::Flow(crate::FlowMsg::Search(query)),
            None,
            Message::Flow(crate::FlowMsg::Search(String::new())),
            None,
        ),
        // The bin the Reading Trail is cleared with, where that one is.
        beside_search(
            Glyph::Bin,
            tr!("Clear Value Flow"),
            flow.map(|_| Message::Flow(crate::FlowMsg::Clear)),
        ),
    );
    // The search first in every state, in one column: the field keeps the
    // keys and its caret as what stands under it changes.
    let mut head = column![search];
    let Some(tree) = flow else {
        return record_empty(head.into(), Glyph::Flow, tr!("No Value Flow"));
    };
    // Being found for the first time, its places are not known; being
    // found again after a change, the ones shown stand meanwhile.
    let pending = app.proj.flow_pending == Some(tree.token);
    let places = tree.node_count();
    head = head.push(tree_head(
        app.sidebar_width,
        &tree.symbol,
        None,
        // None found is said in the view's middle.
        (!pending && places > 0).then(|| trn!("1 place", "{n} places", places)),
        app.proj.flow_pending.is_some(),
        None,
        Vec::new(),
        None,
    ));
    if places == 0 && !pending {
        return record_empty(head.into(), Glyph::Flow, tr!("No Places"));
    }
    let typed = search_words(&app.proj.flow_query);
    let listed = tree.listed(&typed, |node| {
        format!("{}:{}", app.place_of(&node.abs), node.line + 1)
    });
    if listed.is_empty() && !pending {
        return record_empty(head.into(), Glyph::Search, tr!("No Matches"));
    }

    // Words at the sidebar's line for words, as the head's are: the rows
    // stand at its line for boxes, as every tree view's do.
    let words = SIDE_TEXT_X - SIDE_PAD;
    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    let token = tree.token;
    for (role, ids) in listed {
        // Headed as every panel's sections are.
        rows.push(
            container(super::explain_view::section_label(role.heading()))
                .padding(Padding {
                    top: 12.0,
                    right: words,
                    bottom: 4.0,
                    left: words,
                })
                .into(),
        );
        for id in ids {
            rows.push(flow_row(app, tree, id, token));
        }
    }
    // What the cap left out, as a list cut short ends: of the whole list —
    // after what a search found it read as that many more found.
    if typed.is_empty() && tree.more > 0 {
        rows.push(tree_note_row(
            0,
            trn!("… and 1 more", "… and {n} more", tree.more),
        ));
    }
    column![head, tree_rows_at(rows, Some(super::flow_scroll_id()))]
        .height(Fill)
        .into()
}

/// The room between the parts of a Value Flow row's second line, and its
/// band's padding over and under its two lines.
const FLOW_GAP: f32 = 6.0;
const FLOW_ROW_PAD: f32 = 4.0;

/// One place the value stands, as a band of two lines pressed as a whole:
/// the line of code, and under it where that is — after what the line does
/// with the value, in its section's own word, for a row inside a callee,
/// which no heading stands over. The place is on one line, short: from the
/// project's root, or from its package on outside it ([`App::place_of`]),
/// its middle let go where the row is narrower still — whole where the
/// pointer rests. (Its place stood over its code, an absolute path wrapping
/// over five lines for a crate of the registry; "read", "decl", "param"
/// said again on each row what its section's heading says, and "→ render"
/// or "= compute()" what its line of code does, each cut short beside a
/// place cut short; and only the words lit under the pointer, the arrow
/// beside them outside the band.)
fn flow_row<'a>(
    app: &App,
    tree: &'a crate::app::flow::FlowTree,
    id: usize,
    token: u64,
) -> Element<'a, Message> {
    use crate::app::flow::Role;
    let node = tree.node(id);
    let font = crate::fonts::UI;
    // What the band has for its words, past its indent and arrow.
    let room = (app.sidebar_width
        - 2.0 * super::sidebar::SIDE_PAD
        - tree_name_x(node.depth)
        - TREE_ROW_PAD
        - SCROLLBAR_W)
        .max(0.0);
    let arrow: Element<'_, Message> = if node.loading {
        tree_waiting()
    } else if node.role == Role::Passed && node.callee.is_some() {
        super::sidebar::chevron(
            node.expanded,
            Message::Flow(if node.children.is_some() {
                crate::FlowMsg::Toggle { token, id }
            } else {
                crate::FlowMsg::Expand { token, id }
            }),
        )
    } else {
        space().width(super::sidebar::CHEVRON_W).into()
    };
    // Cut with an ellipsis where it is longer than the room, whole where
    // the pointer rests: it ended at the sidebar's edge mid-word.
    let code_line: Element<'a, Message> = if node.classified {
        let shown = super::steady::cut(&node.text, room, ts::SMALL, crate::fonts::CODE);
        let line = text(shown.clone())
            .size(ts::SMALL)
            .font(crate::fonts::CODE)
            .color(theme::fg())
            .wrapping(Wrapping::None);
        if shown == node.text {
            line.into()
        } else {
            super::toolbar::tip_at(line, node.text.clone(), None, tooltip::Position::Bottom)
        }
    } else {
        text(tr!("(line not read)"))
            .size(ts::SMALL)
            .color(theme::dim())
            .wrapping(Wrapping::None)
            .into()
    };
    // Under its section's heading a row's role is said; inside a callee
    // there is no heading over it.
    let label = match node.depth {
        0 => String::new(),
        _ => crate::i18n::caps(node.role.heading()),
    };
    let mut under = row![].spacing(FLOW_GAP).align_y(iced::Center);
    let mut left = room;
    if !label.is_empty() {
        // Half the line at most: the place after it tells two rows apart.
        let shown = super::steady::cut(&label, room / 2.0, ts::CAPTION, font);
        left -= super::steady::width_of(&shown, ts::CAPTION, font) + FLOW_GAP;
        under = under.push(
            text(shown)
                .size(ts::CAPTION)
                .color(theme::fg_muted())
                .wrapping(Wrapping::None),
        );
    }
    let changed = node.changed.then(|| tr!("changed"));
    if let Some(changed) = changed {
        left -= super::steady::width_of(changed, ts::CAPTION, font) + FLOW_GAP;
    }
    // Where it is, only where there is room for some of it to be read.
    if left >= 24.0 {
        let whole = format!("{}:{}", app.place_of(&node.abs), node.line + 1);
        let shown = super::steady::cut_middle(&whole, left, ts::CAPTION);
        let inside = app
            .proj
            .project
            .as_ref()
            .is_some_and(|p| node.abs.starts_with(&p.root));
        let cut = shown != whole;
        let place = text(shown)
            .size(ts::CAPTION)
            .color(theme::dim())
            .wrapping(Wrapping::None);
        under = under.push(if inside && !cut {
            Element::from(place)
        } else {
            // All of it where the pointer rests: the folders left out.
            let all = match inside {
                true => whole,
                false => format!("{}:{}", node.abs.display(), node.line + 1),
            };
            super::toolbar::tip_at(place, all, None, tooltip::Position::Bottom)
        });
    }
    if let Some(changed) = changed {
        under = under.push(
            text(changed)
                .size(ts::CAPTION)
                .color(theme::warning())
                .wrapping(Wrapping::None),
        );
    }
    // The arrow beside the line of code, the row's first.
    let face = row![arrow, column![code_line, under].spacing(1)]
        .spacing(TREE_GAP)
        .padding(iced::padding::left(node.depth as f32 * TREE_INDENT));
    button(container(face).clip(true))
        .style(theme::list_row(false))
        .width(Fill)
        .padding([FLOW_ROW_PAD, TREE_ROW_PAD])
        .on_press(super::heard::row(
            || node.text.clone(),
            Message::Editor(EditorMsg::OpenAbs {
                abs: node.abs.clone(),
                line: Some(node.line + 1),
                push: true,
            }),
        ))
        .into()
}

/// The call-hierarchy tree: a header with the function it is of + a
/// callers/callees toggle, then the lazily-expanded tree.
pub(crate) fn calls_tab(app: &App) -> Element<'_, Message> {
    // Its rows counted from 1, as voice picks them.
    super::heard::list();
    use crate::graph::callgraph::{Direction, NoTree};
    let Some(tree) = &app.proj.call_graph else {
        // Asked for, or waiting for its language server: the mark of work
        // under way alone, where "No Call Hierarchy" stood until it came.
        // So too while the caret rests where the view is about to follow it:
        // opened on a section, it told the reader to move into one.
        let resting = app.proj.call_due.is_some() && app.proj.call_why != Some(NoTree::NoServer);
        if resting || app.proj.call_pending.is_some() || app.proj.call_why == Some(NoTree::Waiting)
        {
            return container(super::late::working("calls")).center(Fill).into();
        }
        // The view's own icon: the Call Graph's stood over it.
        let title = match app.proj.call_why {
            Some(NoTree::NoServer) => tr!("No Language Server"),
            _ if app.calls_of_a_document() => {
                super::panes::into_a_function(app.active_viewer().map(|v| v.abs.as_path()))
            }
            _ => tr!("No Call Hierarchy"),
        };
        return empty_state(Glyph::Network, title, "", None);
    };
    let Some(root) = tree.root() else {
        return empty_state(Glyph::Network, tr!("No Call Hierarchy"), "", None);
    };

    let document = app.tree_of_passages();
    // A press on the tree goes where it names, and the tree stays.
    let go = |abs: &std::path::Path, line: usize| {
        Message::Calls(CallsMsg::Open {
            abs: abs.to_path_buf(),
            line: line + 1,
        })
    };
    let file_of = |path: &std::path::Path| {
        path.file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string()
    };
    // The function asked about heads the tree, where it is beside it, a
    // press away; the rows under it are its callers or its calls.
    let header = tree_head(
        app.sidebar_width,
        &tree.root_name,
        Some(format!(
            "{}:{}",
            file_of(&root.item.path),
            root.item.line + 1
        )),
        None,
        root.loading || app.proj.call_pending.is_some(),
        Some(go(&root.item.path, root.item.line)),
        vec![expand_all(
            Message::Calls(CallsMsg::ExpandAll),
            tree.can_expand(),
        )],
        Some(super::form::segmented_across(
            [Direction::Incoming, Direction::Outgoing].map(|d| {
                let label = match (document, d) {
                    // A passage refers to another, and calls none.
                    (true, Direction::Incoming) => tr!("Used By"),
                    (true, Direction::Outgoing) => tr!("Uses"),
                    (false, d) => crate::i18n::lookup(d.label()),
                };
                (
                    label.to_string(),
                    tree.direction == d,
                    Message::Calls(CallsMsg::Direction),
                )
            }),
        )),
    );
    // The function asked about has none: said in the view's middle.
    if root.children.as_ref().is_some_and(|c| c.is_empty()) && root.hidden == 0 {
        let none = match (document, tree.direction) {
            (true, Direction::Incoming) => tr!("No Uses"),
            (true, Direction::Outgoing) => tr!("No References"),
            (false, direction) => crate::i18n::lookup(direction.none()),
        };
        return column![header, tree_none(Glyph::Network, none)].into();
    }

    // The function the caret is in: its rows are lit.
    let here = app.caret_function().and_then(|f| match f.id {
        crate::explain::Node::Function { file, .. } => Some((file, f.line)),
        _ => None,
    });
    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    // What the tree's size cap held back of a row's rows, said after the
    // last of them: each waits here until the rows under its own are done.
    let mut held: Vec<(usize, String)> = Vec::new();
    for id in tree.visible() {
        let node = tree.node(id);
        while held.last().is_some_and(|(depth, _)| *depth >= node.depth) {
            let (depth, note) = held.pop().unwrap();
            rows.push(tree_note_row(depth, note));
        }
        // The root heads the tree: its rows start with what is under it.
        if node.depth != 0 {
            // Expansion affordance: an arrow for fetchable nodes, a loop
            // glyph for recursion, blank for a leaf with no further calls.
            let arrow: Element<'_, Message> = if node.loading {
                tree_waiting()
            } else if node.cyclic {
                tree_mark(Glyph::Restart, tr!("Recursion"))
            } else if !node.opens() {
                // Nothing under it — or not known to have anything: asked
                // ahead, it gets its arrow once there is something to open.
                space().width(super::sidebar::CHEVRON_W).into()
            } else {
                // Names the tree it was drawn from: node ids are bare
                // indices, so a click that lands after a direction flip or
                // a new hierarchy must act on nothing rather than on the
                // new tree's node `id`.
                super::sidebar::chevron(
                    node.expanded,
                    Message::Calls(CallsMsg::ExpandNode {
                        token: tree.token,
                        id,
                    }),
                )
            };
            // A caller's row goes to the line that makes the call — it went
            // to the top of the caller, the call still to be found in it —
            // a callee's to where it is defined.
            let line = match (tree.direction, node.item.site) {
                (Direction::Incoming, Some((line, _))) => line,
                _ => node.item.line,
            };
            rows.push(tree_band(
                app.sidebar_width,
                node.depth - 1,
                arrow,
                node.item.name.clone(),
                format!("{}:{}", file_of(&node.item.path), line + 1),
                false,
                here.as_ref()
                    .is_some_and(|(file, at)| *file == node.item.path && *at == node.item.line),
                Some(go(&node.item.path, line)),
            ));
        }
        if let Some(note) = tree.hidden_note(id) {
            held.push((node.depth, note));
        }
    }
    while let Some((depth, note)) = held.pop() {
        rows.push(tree_note_row(depth, note));
    }
    column![header, tree_rows(rows)].into()
}

/// The Imports view: the file it is of at its head, the switch between what
/// that file imports and what imports it, what the project's cycles and the
/// index's limits say of it, then the tree — the project's files first,
/// opened up row by row, the packages from outside after them.
pub(crate) fn imports_tab(app: &App) -> Element<'_, Message> {
    // Its rows counted from 1, as voice picks them.
    super::heard::list();
    use crate::imports::Target;

    let Some(tree) = &app.proj.import_tree else {
        // The empty state the Calls and Flow tabs beside it have: two dim
        // lines in a corner read as another style. The tree is of the open
        // file: with none, said as the Notes and Progress views say it
        // ("No File Focused" named the same thing another way).
        return empty_state(Glyph::ImportGraph, tr!("No File Open"), "", None);
    };

    use crate::graph::imports::Dir;
    // A press on the tree goes where it names, and the tree stays.
    let go = |abs: &std::path::Path, line: usize| {
        Message::Graph(GraphMsg::ImportOpen {
            abs: abs.to_path_buf(),
            line: (line > 0).then_some(line),
        })
    };
    // The file the tree is of heads it, its folder beside it; the rows
    // under it are what it imports, or what imports it.
    let header = tree_head(
        app.sidebar_width,
        &tree.root_name,
        Some(tree.node(0).detail.clone()).filter(|d| !d.is_empty()),
        None,
        false,
        Some(go(&tree.root_path, 0)),
        vec![expand_all(
            Message::Graph(GraphMsg::ImportExpandAll),
            tree.can_expand(),
        )],
        Some(super::form::segmented_across(
            [Dir::Imports, Dir::Importers].map(|d| {
                (
                    crate::i18n::lookup(d.label()).to_string(),
                    tree.direction == d,
                    Message::Graph(GraphMsg::ImportDirection),
                )
            }),
        )),
    );

    // The file being read: its rows are lit.
    let reading = app.active_viewer().map(|v| v.abs.as_path());
    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    // What the tree's size cap held back of a row's rows, said after the
    // last of them: each waits here until the rows under its own are done.
    let mut held: Vec<(usize, String)> = Vec::new();
    for id in tree.visible() {
        let node = tree.node(id);
        while held.last().is_some_and(|(depth, _)| *depth >= node.depth) {
            let (depth, note) = held.pop().unwrap();
            rows.push(tree_note_row(depth, note));
        }
        // The root heads the tree: its rows start with what is under it.
        if node.depth > 0 {
            // The file whose import this row is: where a row that has no
            // file of its own to open goes.
            let importer = node
                .parent
                .and_then(|p| tree.get(p))
                .and_then(|p| match &p.target {
                    Target::Internal(file) => Some(file.as_path()),
                    _ => None,
                });
            let (arrow, detail, dim, here, press): (Element<'_, Message>, _, _, _, _) =
                match &node.target {
                    Target::Internal(path) => {
                        // A file already on the way down marks the cycle; one
                        // with nothing under it has no arrow; the rest open.
                        let arrow = if node.cyclic {
                            tree_mark(Glyph::Restart, tr!("Import Cycle"))
                        } else if node.children.as_ref().is_some_and(|c| c.is_empty()) {
                            space().width(super::sidebar::CHEVRON_W).into()
                        } else {
                            super::sidebar::chevron(
                                node.expanded,
                                Message::Graph(GraphMsg::ImportExpand {
                                    token: app.proj.import_tree_token,
                                    id,
                                }),
                            )
                        };
                        // A file that imports the one above it opens at the
                        // line that does — at its top, the import was still
                        // to be found; one that is imported, at its top.
                        let line = match tree.direction {
                            Dir::Importers => node.line,
                            Dir::Imports => 0,
                        };
                        (
                            arrow,
                            node.detail.clone(),
                            false,
                            reading == Some(path.as_path()),
                            Some(go(path, line)),
                        )
                    }
                    // What comes from outside the project, and what was not
                    // found: marked in the arrow's place — "external" stood
                    // after every one of a dozen packages — and pressed to
                    // go to the line that imports it, where they were dead.
                    Target::External(_) => (
                        tree_mark(Glyph::Cube, tr!("External Package")),
                        String::new(),
                        true,
                        false,
                        importer.map(|file| go(file, node.line)),
                    ),
                    Target::Unresolved(_) => (
                        tree_mark(Glyph::Help, tr!("Not Found")),
                        String::new(),
                        true,
                        false,
                        importer.map(|file| go(file, node.line)),
                    ),
                };
            rows.push(tree_band(
                app.sidebar_width,
                node.depth - 1,
                arrow,
                node.label.clone(),
                detail,
                dim,
                here,
                press,
            ));
        }
        // The tree's node cap cut this node short: say how many it holds back.
        if let Some(note) = tree.hidden_note(id) {
            held.push((node.depth, note));
        }
    }
    while let Some((depth, note)) = held.pop() {
        rows.push(tree_note_row(depth, note));
    }

    // Both notes sit in slots that are always there (zero-size while there
    // is nothing to say), so one appearing never moves the tree's scrollable
    // to another position — where iced would rebuild it at the top.
    let cycles = import_cycles_note(app, &tree.root_path);
    // The graph under this tree is built from the symbol index; files the
    // index had to leave out have no edges here, so say which were left out.
    let capped = index_left_out_note(app);
    // The file has none: said in the view's middle, where the view stood
    // empty under its switch.
    let body = if rows.is_empty() {
        tree_none(
            Glyph::ImportGraph,
            crate::i18n::lookup(tree.direction.none()),
        )
    } else {
        tree_rows(rows)
    };
    column![header, cycles, capped, body].into()
}

/// How deep the variables panel opens values into values.
const MAX_VAR_DEPTH: usize = 12;

/// The names debug adapters give their scopes and groups ("Locals",
/// debugpy's "special variables"), in the reader's language: in Chinese
/// and French the Variables column still said "Locals", "Globals" and
/// "class variables". What no adapter commonly says stays as it came.
const ADAPTER_NAMES: &[&str] = &[
    tr_noop!("Locals"),
    tr_noop!("Globals"),
    tr_noop!("Arguments"),
    tr_noop!("Registers"),
    tr_noop!("Statics"),
    tr_noop!("Closure"),
    tr_noop!("Return value"),
    tr_noop!("special variables"),
    tr_noop!("function variables"),
    tr_noop!("class variables"),
    tr_noop!("protected variables"),
];

fn adapter_name(name: &str) -> String {
    // One name for one thing, whichever debugger says it: rdbg's "Local
    // variables" and Node's "Local" beside debugpy's and lldb's "Locals".
    let name = match name {
        "Local" | "Local variables" => "Locals",
        "Global" | "Global variables" => "Globals",
        other => other,
    };
    match ADAPTER_NAMES.iter().find(|&&known| known == name) {
        Some(&known) => crate::i18n::lookup(known).to_string(),
        None => name.to_string(),
    }
}

/// `vars` as the panel's rows, `depth` levels in: `name = value`, a value
/// with children opening and closing on a click, its children under it
/// once read. A group with no value of its own (debugpy's "class
/// variables") says only its name: it was drawn "class variables =".
fn push_var_rows<'a>(
    app: &'a App,
    vars: &'a [crate::dap::Variable],
    depth: usize,
    room: f32,
    out: &mut Vec<Element<'a, Message>>,
) {
    for v in vars {
        let reference = v.variables_reference;
        let opens = reference > 0 && depth < MAX_VAR_DEPTH;
        let open = opens && app.debug.open_vars.contains(&reference);
        let marker: Element<'a, Message> = if opens {
            glyph::icon(
                if open {
                    Glyph::ChevronDown
                } else {
                    Glyph::ChevronRight
                },
                theme::dim(),
                10.0,
            )
        } else {
            space().width(10).into()
        };
        // A name and its value as the fake debugger's and the watches set
        // theirs: the name in the accent, both in the code's face. Names
        // in the warning colour read as "changed", which is what the fake
        // debugger marks with it.
        // Its indent as the line's own margin: a part of the line, it took
        // the line's gap after it once it had a width — a first level 15
        // in, the rest 12 each, and the "…" of values being read 3 short
        // of where they would stand.
        let mut line = row![
            marker,
            text(if v.value.is_empty() && opens {
                adapter_name(&v.name)
            } else {
                v.name.clone()
            })
            .size(ts::SMALL)
            .font(crate::fonts::CODE)
            .color(theme::accent()),
        ]
        .spacing(3)
        .padding(iced::padding::left(depth as f32 * 12.0))
        .align_y(iced::Center);
        let mut cut = false;
        if !v.value.is_empty() {
            // What is left of the column for the value, cut to it with an
            // ellipsis; whole where the pointer rests (below).
            let w = |s: &str, font| super::steady::width_of(s, ts::SMALL, font);
            let left = room
                - depth as f32 * 12.0
                - 10.0
                - w(&v.name, crate::fonts::CODE)
                - w("=", crate::fonts::UI)
                - 3.0 * 3.0;
            let shown = super::steady::cut(&v.value, left.max(0.0), ts::SMALL, crate::fonts::CODE);
            cut = shown != v.value;
            line = line
                .push(text("=").size(ts::SMALL).color(theme::dim()))
                .push(
                    text(shown)
                        .size(ts::SMALL)
                        .font(crate::fonts::CODE)
                        .color(theme::fg())
                        .wrapping(Wrapping::None),
                );
        }
        let row: Element<'a, Message> = if opens {
            button(line)
                .style(theme::list_row(false))
                .padding(0)
                .on_press(super::heard::said(
                    &v.name,
                    Message::Debug(DebugMsg::ToggleVar(reference)),
                ))
                .into()
        } else {
            line.into()
        };
        // A value too long for its column, whole where the pointer rests:
        // "order = Order(customer" was all a reader could see. Whenever it
        // is cut, whatever its length: counted by letters, a short value
        // cut in a narrow column had no tip.
        out.push(if cut {
            let whole: String = v.value.chars().take(600).collect();
            super::toolbar::tip_wrapped(
                row,
                format!("{} = {}", v.name, whole),
                iced::widget::tooltip::Position::Top,
            )
        } else {
            row
        });
        if open {
            match app.debug.var_children.get(&reference) {
                Some(children) => push_var_rows(app, children, depth + 1, room, out),
                None => out.push(
                    row![
                        space().width((depth + 1) as f32 * 12.0 + 13.0),
                        text("…").size(ts::SMALL).color(theme::dim()),
                    ]
                    .into(),
                ),
            }
        }
    }
}

/// A question to try in pieces: each with whether it is a name from the
/// code (written in backticks), to be set in the code font. A backtick with
/// no pair sets nothing apart: the question is one plain piece, without it.
pub(crate) fn question_pieces(q: &str) -> Vec<(String, bool)> {
    if q.matches('`').count() % 2 == 1 {
        return vec![(strip_backticks(q), false)];
    }
    q.split('`')
        .enumerate()
        .filter(|(_, piece)| !piece.is_empty())
        // Odd pieces sat between a pair of backticks.
        .map(|(i, piece)| (piece.to_string(), i % 2 == 1))
        .collect()
}

/// A chunk of a run's output, in the code's font and wrapped: in its
/// terminal colours where the program wrote them (sbt's, MUnit's, a test
/// runner's `\x1b[31m…`), drawn as colours, not as escape codes.
fn output_text<'a>(chunk: &str, color: iced::Color) -> Element<'a, Message> {
    if !chunk.contains('\x1b') {
        return text(chunk.to_string())
            .size(ts::SMALL)
            .font(crate::fonts::CODE)
            .color(color)
            .wrapping(Wrapping::WordOrGlyph)
            .into();
    }
    let spans: Vec<iced::widget::text::Span<'a, Message>> = clew_core::notebook::ansi_spans(chunk)
        .into_iter()
        .map(|(run, ansi)| {
            iced::widget::span(run)
                .color(ansi.map_or(color, theme::ansi))
                .font(crate::fonts::CODE)
        })
        .collect();
    iced::widget::rich_text(spans)
        .size(ts::SMALL)
        .font(crate::fonts::CODE)
        .wrapping(Wrapping::WordOrGlyph)
        .into()
}

/// An answer on its way, where its first line will stand and as tall as
/// it, so nothing moves as the words land: the wave the pill shows for the
/// same wait with the card put away. The app's busy mark stood here — two
/// arrows going round alone under the question, which read as a button to
/// ask it again.
fn answer_coming<'a>() -> Element<'a, Message> {
    container(super::meter::ripple(&crate::ui::askfloat::PILL_BARS))
        .height((theme::PROSE_SIZE * 1.6).ceil())
        .align_y(iced::Center)
        .into()
}

/// How wide the bar for each of [`questions_coming`] is: a question's
/// width, uneven as theirs are. Each takes a line of the card to itself,
/// and they stand two to a line in the large window, as the questions do.
const QUESTION_WAIT: [f32; crate::app::suggest::SHOWN] = [296.0, 248.0, 322.0, 268.0];
/// How tall each is: the bar that keeps a line on the setup sheet.
const QUESTION_WAIT_H: f32 = 8.0;
/// Between the lines questions to try wrap onto.
const QUESTION_GAP: f32 = 4.0;

/// The height of a question to try: its words' line and the 3 over and
/// under them.
fn question_line() -> f32 {
    iced::widget::text::LineHeight::default()
        .to_absolute(ts::SMALL.into())
        .0
        + 6.0
}

/// The room `count` questions to try will stand in, the column `width`
/// wide, with a quiet bar for each once the wait has lasted
/// ([`super::late`]): nothing turns, and nothing moves as they land. Laid
/// out as the questions are, wrapping onto the lines they will.
fn questions_coming<'a>(count: usize, width: f32) -> Element<'a, Message> {
    let line = question_line();
    let bars = QUESTION_WAIT.iter().take(count).map(|across| {
        container(
            container(space().width(across.min(width)).height(QUESTION_WAIT_H)).style(theme::chip),
        )
        .height(line)
        .align_y(iced::Center)
        .into()
    });
    super::late::late(
        "questions to try",
        Row::with_children(bars).spacing(QUESTION_GAP).wrap(),
    )
}

/// A question to try, as the reader reads it: names from the code set in
/// the code font, the rest as prose ([`question_pieces`]).
fn question_text<'a>(q: &str) -> Element<'a, Message> {
    let spans: Vec<iced::widget::text::Span<'a, Message>> = question_pieces(q)
        .into_iter()
        .map(|(piece, code)| {
            let span = iced::widget::span(piece).color(theme::accent());
            if code {
                span.font(crate::fonts::CODE)
            } else {
                span
            }
        })
        .collect();
    iced::widget::rich_text(spans).size(ts::SMALL).into()
}
