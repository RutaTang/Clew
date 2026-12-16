//! Step Through Proof's panel (see `app::proof`): the tactic shown, the
//! goals before and after it — what it brought, changed and closed marked —
//! and the proof's steps to go to.

use super::*;
// Explicit macro imports shadow the glob from `super`, disambiguating
// iced's column!/row! from the prelude macros of the same name.
use iced::widget::{column, row};

use clew_core::leanproof::{self, Change};

use super::fakerun::{control, heading, rule};
use super::mathflow::MathFlow;
use crate::ProofMsg;
use crate::app::leanmath::{Lead, MARK_CHANGED, MARK_NEW, Term};
use crate::app::proof::ProofWalk;

/// One em of a goal's mathematics: a little over the code's size beside
/// it, whose letters stand taller in their em than a formula's do.
pub(crate) const MATH_EM: f32 = ts::SMALL * 1.2;
/// The air over and under a row of mathematics.
const ROW_AIR: f32 = 2.0;
/// The room a row keeps for the mark of what a step brought or changed,
/// in ems.
const MARK_SLOT: f32 = 1.4;

/// Math Notation's switch: a sum's sign, lit while goals and statements
/// are drawn as mathematics, named where the pointer rests. `side` is
/// the control's, `mark` its glyph's: those of the controls it stands
/// among.
pub(crate) fn math_toggle<'a>(app: &App, side: f32, mark: f32) -> Element<'a, Message> {
    let name = tr!("Math Notation");
    let mark = glyph::icon(Glyph::MathNotation, theme::fg(), mark);
    let b = button(
        container(mark)
            .width(Fill)
            .height(Fill)
            .align_x(iced::Center)
            .align_y(iced::Center),
    )
    .style(theme::icon_button(app.show_lean_math))
    .padding(0)
    .width(Length::Fixed(side))
    .height(Length::Fixed(side))
    .on_press(super::heard::said(
        name,
        Message::Proof(ProofMsg::ToggleMath),
    ));
    super::toolbar::tip_at(b, name, None, tooltip::Position::Top)
}

/// A row as Lean writes it: what leads it, then its term.
fn lean_text(lead: &Lead, lean: &str) -> String {
    match lead {
        Lead::None => lean.to_string(),
        Lead::Names(names) if names.is_empty() => lean.to_string(),
        Lead::Names(names) => format!("{} : {lean}", names.join(" ")),
        Lead::Target => format!("⊢ {lean}"),
        Lead::Defined(what) => format!("{what} : {lean}"),
        Lead::Value => format!(":= {lean}"),
    }
}

/// One row of a goal or a statement: as mathematics where Math Notation
/// is on and the row's formula is drawn, else as Lean writes it. `mark`
/// is what a step did to it (`+`, `~`); `marks` says the rows about it
/// may have one, so all keep the room.
pub(crate) fn math_row<'a>(
    app: &App,
    lead: &Lead,
    term: &Term,
    color: iced::Color,
    mark: Option<&'static str>,
    marks: bool,
) -> Element<'a, Message> {
    let flow = app
        .show_lean_math
        .then(|| app.lean_math.flow(lead, term))
        .flatten();
    let drawn_mark = mark.map(|m| {
        app.lean_math.mark(match m {
            "+" => MARK_NEW,
            _ => MARK_CHANGED,
        })
    });
    // A mark that is not drawn leaves the row to Lean's text, whole.
    if let Some(flow) = flow
        && drawn_mark.as_ref().is_none_or(|m| m.is_some())
    {
        let flow = MathFlow::new(flow.lead, flow.pieces, MATH_EM, color)
            .marked(drawn_mark.flatten(), if marks { MARK_SLOT } else { 0.0 });
        // Air between rows of formulas: more than between the lines one
        // of them breaks into, so each row reads as one thing.
        return container(flow).padding([ROW_AIR, 0.0]).into();
    }
    let before = match (mark, marks) {
        (Some(mark), _) => format!("{mark} "),
        (None, true) => "  ".to_string(),
        (None, false) => String::new(),
    };
    text(format!("{before}{}", lean_text(lead, &term.lean)))
        .size(ts::SMALL)
        .font(crate::fonts::CODE)
        .color(color)
        .wrapping(Wrapping::WordOrGlyph)
        .into()
}

/// What a declaration states, row by row: what it assumes, then what it
/// claims — of a definition, what it defines and its value.
pub(crate) fn statement_rows<'a>(
    app: &App,
    shown: &crate::app::leanmath::ShownStatement,
) -> Vec<Element<'a, Message>> {
    shown
        .rows()
        .iter()
        .map(|(lead, term)| math_row(app, lead, term, theme::fg(), None, false))
        .collect()
}

/// The bottom panel's proof: being asked, why it could not be, or its
/// steps.
pub(crate) fn proof_panel(app: &App) -> Element<'_, Message> {
    let Some(walk) = app.proj.proof.as_ref() else {
        return space().into();
    };
    let ready = walk.goals.is_some();
    let total = walk.steps.len();
    // Where in it; while the Lean server is asked, the mark of work under
    // way in that place.
    let status = if walk.failed.is_some() {
        Some(tr!("no answer").to_string())
    } else if !ready {
        None
    } else {
        Some(tr!("step {n} of {total}", n = walk.at + 1, total = total).to_string())
    };
    let status: Element<'_, Message> = match status {
        Some(status) => text(status)
            .size(ts::SMALL)
            .color(theme::dim())
            .wrapping(Wrapping::None)
            .into(),
        None => super::late::working("proof"),
    };
    // The panel's head above already says "Proof": here, which proof and
    // where in it.
    let lead = row![
        text(walk.name.clone())
            .size(ts::SMALL)
            .font(crate::fonts::CODE)
            .color(theme::accent())
            .wrapping(Wrapping::None),
        status,
    ]
    .spacing(8)
    .align_y(iced::Center);
    let last = total.saturating_sub(1);
    // The steps as the debuggers step, each its glyph alone, named where
    // the pointer rests, and in the fake debugger's order: on, then back.
    // Words led by arrows ("◀ Back") were a second way of drawing them.
    // With no goals to walk — the server still asked, or giving none —
    // every step is off; at an end of the proof, the steps past it.
    let answered = walk.failed.is_none() && ready;
    let back = answered && walk.at > 0;
    let on = answered && walk.at < last;
    let step = |glyph, name, msg, able| {
        super::panels::step_control(glyph, name, None, Message::Proof(msg), able)
    };
    let steps = row![
        step(Glyph::Continue, tr!("Last Step"), ProofMsg::Goto(last), on),
        step(Glyph::StepOver, tr!("Next Step"), ProofMsg::Step(true), on),
        step(
            Glyph::StepBack,
            tr!("Previous Step"),
            ProofMsg::Step(false),
            back
        ),
        step(Glyph::Restart, tr!("Start Over"), ProofMsg::Goto(0), back),
    ]
    .spacing(super::panels::CONTROL_GAP)
    .align_y(iced::Center);
    // Close in words, before the hairline and the steps: no run's tab
    // here, with a × of its own, to close it by.
    let header = row![
        container(lead).width(Fill).clip(true),
        math_toggle(
            app,
            super::panels::CONTROL_BTN,
            super::panels::CONTROL_GLYPH,
        ),
        control(tr!("Close"), Message::Proof(ProofMsg::Close), true),
        rule(),
        steps,
    ]
    .spacing(8)
    .align_y(iced::Center);
    let body: Element<'_, Message> = if let Some(why) = walk.failed.as_ref() {
        super::panels::debug_col(vec![
            text(tr!(
                "The Lean server gave no goals: {why}",
                why = why.clone()
            ))
            .size(ts::SMALL)
            .color(theme::danger())
            .into(),
        ])
    } else if !ready {
        // The header's mark says the Lean server is being asked.
        super::panels::debug_col(Vec::new())
    } else {
        proof_columns(app, walk)
    };
    container(column![header, body].spacing(6).padding([8, 12]))
        .width(Fill)
        .height(Fill)
        .style(theme::on_sheet)
        .into()
}

/// The steps, the goals before the one shown, and the goals after it.
fn proof_columns<'a>(app: &'a App, walk: &'a ProofWalk) -> Element<'a, Message> {
    let mut steps: Vec<Element<'_, Message>> = vec![heading(tr!("STEPS"))];
    for (i, step) in walk.steps.iter().enumerate() {
        let words = if i == 0 {
            tr!("(start)").to_string()
        } else {
            step.text.clone()
        };
        steps.push(
            button(
                text(words.clone())
                    .size(ts::SMALL)
                    .font(crate::fonts::CODE)
                    .color(if i == walk.at {
                        theme::fg()
                    } else {
                        theme::fg_muted()
                    })
                    .wrapping(Wrapping::None),
            )
            .style(theme::list_row(i == walk.at))
            .width(Fill)
            .padding([1, 6])
            .on_press(super::heard::said(
                &words,
                Message::Proof(ProofMsg::Goto(i)),
            ))
            .into(),
        );
    }
    let before = walk.before(walk.at);
    let after = walk.after(walk.at);
    let mut was: Vec<Element<'_, Message>> = vec![heading(tr!("GOALS BEFORE"))];
    match before {
        Some(goals) => was.extend(goal_rows(app, goals, None)),
        None => was.push(
            text(tr!("The proof starts here."))
                .size(ts::SMALL)
                .color(theme::dim())
                .into(),
        ),
    }
    let mut now: Vec<Element<'_, Message>> = vec![heading(tr!("GOALS AFTER"))];
    match after {
        Some([]) => now.push(
            text(tr!("No goals left. The proof is complete."))
                .size(ts::SMALL)
                .color(theme::success())
                .into(),
        ),
        Some(goals) => {
            if let Some(closed) = before
                .map(<[String]>::len)
                .and_then(|b| b.checked_sub(goals.len()))
                .filter(|&n| n > 0)
            {
                now.push(
                    text(trn!("1 goal closed", "{n} goals closed", closed))
                        .size(ts::SMALL)
                        .color(theme::success())
                        .into(),
                );
            }
            now.extend(goal_rows(app, goals, before));
        }
        None => now.push(
            text(tr!("The Lean server has no tactic state here."))
                .size(ts::SMALL)
                .color(theme::dim())
                .into(),
        ),
    }
    row![
        super::panels::debug_col(steps),
        super::panels::debug_col(was),
        super::panels::debug_col(now)
    ]
    .spacing(6)
    .height(Fill)
    .into()
}

/// Each goal of `goals`: its case, its hypotheses and what is to be shown;
/// next to `before`, what is new marked `+` and what changed `~`, in their
/// colours, and a target that changed in the accent.
pub(crate) fn goal_rows<'a>(
    app: &App,
    goals: &[String],
    before: Option<&[String]>,
) -> Vec<Element<'a, Message>> {
    let prior = before
        .and_then(|b| b.first())
        .map(|g| leanproof::parse_goal(g));
    // Beside the goals before, every row keeps room for a mark.
    let marks = before.is_some();
    let mut rows: Vec<Element<'a, Message>> = Vec::new();
    for (i, text_of) in goals.iter().enumerate() {
        let goal = leanproof::parse_goal(text_of);
        // The goal a tactic works on is the first; the rest wait their
        // turn, compared with nothing.
        let against = if i == 0 { prior.as_ref() } else { None };
        if let Some(case) = &goal.case {
            rows.push(
                text(format!("case {case}"))
                    .size(ts::CAPTION)
                    .font(crate::fonts::CODE)
                    .color(theme::dim())
                    .into(),
            );
        }
        let changes = leanproof::hyp_changes(against, &goal);
        let defined = clew_core::leanmath::defined_in(&goal);
        for ((names, ty), change) in goal.hyps.iter().zip(changes) {
            let (mark, color) = match change {
                Change::New => (Some("+"), theme::success()),
                Change::Changed => (Some("~"), theme::warning()),
                Change::Same => (None, theme::fg()),
            };
            rows.push(math_row(
                app,
                &Lead::Names(names.clone()),
                &Term::new(ty, &defined),
                color,
                mark,
                marks,
            ));
        }
        let target_changed = against.is_some_and(|b| b.target != goal.target);
        let color = if target_changed {
            theme::accent()
        } else {
            theme::fg()
        };
        rows.push(math_row(
            app,
            &Lead::Target,
            &Term::new(&goal.target, &defined),
            color,
            None,
            marks,
        ));
        if i + 1 < goals.len() {
            rows.push(space().height(6).into());
        }
    }
    rows
}
