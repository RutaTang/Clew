//! The interactive-tutorial overlay: a spotlight that dims everything except the
//! region a step is about, plus a callout card placed next to it.

use super::*;
// Explicit macro imports shadow the glob from `super`, disambiguating
// iced's column!/row! from the prelude macros of the same name.
use iced::widget::{column, row};

use crate::app::tutorial::{Anchor, Chapter, TutStep, chapters, steps};
use crate::ui::StripTool;
use crate::ui::seen::{self, What};
use crate::ui::slide::{GLIDE, eased, slide};

/// Half the side of the spotlight hole over a single strip tool.
const TOOL_HOLE_HALF: f32 = 19.0;
/// Gap between the callout card and the region it points at.
const CARD_GAP: f32 = 24.0;
/// The room the card keeps from the window's edges, over the sidebar.
const CARD_EDGE: f32 = 14.0;

/// The screen rectangle a step lights, or `None` where it lights nothing
/// (the welcome and the last card), its panel happens to be closed, or what
/// it lights is framed as it is drawn ([`hole_of`]).
///
/// Every number comes from the chrome that is actually drawn: the top bar's
/// height (`ui::toolbar`), the strip's slots and its menus, the update
/// banner's height when one shows (it pushes the body down), the sheet's
/// margins and header (`ui::sheet`), the panels the view actually shows
/// (`right_panel_shown`) with the divider strip beside the sidebar and the
/// bottom panel (the margin's lies over its edge), and the status bar's
/// height.
pub(crate) fn region_rect(app: &App, anchor: Anchor) -> Option<iced::Rectangle> {
    let ww = app.window_width;
    let wh = app.window_height;
    let divider = crate::resize::THICKNESS;
    // The sidebar's divider lies over its edge, taking no room of its own.
    let sidebar = if app.show_left_sidebar {
        app.sidebar_width
    } else {
        0.0
    };
    // So does the margin's.
    let right = if right_panel_shown(app) {
        super::panes::margin_w(app)
    } else {
        0.0
    };
    let bottom = if app.show_bottom {
        app.bottom_shown_height() + divider
    } else {
        0.0
    };
    let top = TOOLBAR_H + update_banner_height(app);
    // The sheet: between the sidebar and the strip, its gap kept to the
    // strip, down to the status bar.
    let sheet_right = ww - STRIP_W - SHEET_GAP;
    let sheet_bottom = wh - STATUSBAR_H;
    // Its panes start under its header and end above the bottom panel.
    let main_top = top + sheet_header_height(app);
    let main_bot = sheet_bottom - bottom;
    let rect = |x: f32, y: f32, w: f32, h: f32| {
        Some(iced::Rectangle {
            x,
            y,
            width: w,
            height: h,
        })
    };
    match anchor {
        Anchor::Center | Anchor::Graph | Anchor::Ask | Anchor::FakeSheet | Anchor::WhyRow => None,
        Anchor::Window => rect(0.0, 0.0, ww, wh),
        Anchor::Sidebar => (sidebar > 1.0).then(|| {
            iced::Rectangle::new(iced::Point::new(0.0, top), {
                iced::Size::new(sidebar, sheet_bottom - top)
            })
        }),
        Anchor::Page => rect(sidebar, top, sheet_right - sidebar, sheet_bottom - top),
        Anchor::Code => rect(
            sidebar,
            main_top,
            sheet_right - sidebar,
            main_bot - main_top,
        ),
        Anchor::Main => rect(
            sidebar,
            main_top,
            sheet_right - sidebar - right,
            main_bot - main_top,
        ),
        // The margin: its notes, beside the code.
        Anchor::RightTop if right > 1.0 => {
            rect(sheet_right - right, main_top, right, main_bot - main_top)
        }
        Anchor::RightTop => None,
        Anchor::Panel if app.show_bottom => rect(sidebar, main_bot, sheet_right - sidebar, bottom),
        Anchor::Panel => None,
        // The top bar's two arrows, past its left cluster.
        Anchor::Arrows => rect(left_cluster_w(app), 0.0, NAV_W, TOOLBAR_H),
        Anchor::FileTools => file_tools_rect(app),
        Anchor::ViewMenu => rect(
            view_menu_left(app),
            view_menu_top(app),
            view_menu_w(app),
            view_menu_height(),
        ),
        Anchor::Tools(from, to) => {
            let (from, to) = (tool_center(app, from), tool_center(app, to));
            rect(
                from.x - TOOL_HOLE_HALF,
                from.y - TOOL_HOLE_HALF,
                2.0 * TOOL_HOLE_HALF,
                to.y - from.y + 2.0 * TOOL_HOLE_HALF,
            )
        }
    }
}

/// The centre of `tool` on the strip: a way to run folded into the bug's
/// menu, where the strip is short, is the bug.
fn tool_center(app: &App, tool: StripTool) -> iced::Point {
    let folded = super::toolbar::RUN_TOOLS.contains(&tool) && !super::toolbar::runs_on_strip(app);
    strip_tool_center(app, if folded { StripTool::RunMenu } else { tool })
}

/// What a step lights: nothing, a place known from the window's own
/// measures, or a thing as it is drawn — Ask's card, a sheet, a menu's row
/// — whose size is what it holds.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Hole {
    None,
    At(iced::Rectangle),
    Seen(Option<iced::window::Id>, What),
}

impl Hole {
    /// Where it is now; `Err` while it has not been drawn.
    fn now(self) -> Result<Option<iced::Rectangle>, ()> {
        match self {
            Hole::None => Ok(None),
            Hole::At(at) => Ok(Some(at)),
            Hole::Seen(window, what) => seen::place(window, what).map(Some).ok_or(()),
        }
    }
}

fn hole_of(app: &App, anchor: Anchor) -> Hole {
    match anchor {
        Anchor::Graph => Hole::Seen(app.main_window, What::Graph),
        Anchor::Ask => Hole::Seen(app.main_window, What::AskCard),
        Anchor::FakeSheet => Hole::Seen(app.main_window, What::FakeSheet),
        Anchor::WhyRow => Hole::Seen(app.main_window, What::WhyRow),
        anchor => region_rect(app, anchor).map_or(Hole::None, Hole::At),
    }
}

/// Whether the step on screen shows Jump Mode: its codes are on every
/// control, as ⌘J puts them there — to be looked at, the keys the tour's.
pub(crate) fn tour_shows_codes(app: &App) -> bool {
    app.tutorial
        .and_then(|at| steps(app).into_iter().nth(at))
        .is_some_and(|step| step.anchor == Anchor::Window)
}

/// The rectangle `t` (eased) of the way from `a` to `b`. Nothing — the whole
/// window dimmed — is a hole of no size in the middle of the other: the hole
/// opens out of it, or closes into it.
fn between(
    a: Option<iced::Rectangle>,
    b: Option<iced::Rectangle>,
    t: f32,
) -> Option<iced::Rectangle> {
    let point = |r: iced::Rectangle| iced::Rectangle {
        x: r.center_x(),
        y: r.center_y(),
        width: 0.0,
        height: 0.0,
    };
    let mix = |a: iced::Rectangle, b: iced::Rectangle| iced::Rectangle {
        x: a.x + (b.x - a.x) * t,
        y: a.y + (b.y - a.y) * t,
        width: a.width + (b.width - a.width) * t,
        height: a.height + (b.height - a.height) * t,
    };
    match (a, b) {
        (Some(a), Some(b)) => Some(mix(a, b)),
        (None, Some(b)) => Some(mix(point(b), b)),
        (Some(a), None) if t < 1.0 => Some(mix(a, point(a))),
        _ => None,
    }
}

/// The spotlight's way from one hole to the next: where it set out from,
/// where it is going, when it set out, and the frame being drawn — and
/// when the tour began, for the veil coming up.
#[derive(Debug, Default)]
pub(crate) struct Glide {
    from: Option<iced::Rectangle>,
    to: Option<iced::Rectangle>,
    since: Option<std::time::Instant>,
    now: Option<std::time::Instant>,
    began: Option<std::time::Instant>,
}

impl Glide {
    /// How far along the glide is at `now` (eased), 1 once it is there.
    fn progress(&self, now: std::time::Instant) -> f32 {
        match self.since {
            Some(since) => eased(now.duration_since(since).as_secs_f32() / GLIDE.as_secs_f32()),
            None => 1.0,
        }
    }

    /// A frame at `now`, the hole to show being `hole`: a new hole sets
    /// out from where the last was drawn. Whether another frame is wanted.
    pub(crate) fn frame(&mut self, hole: Option<iced::Rectangle>, now: std::time::Instant) -> bool {
        self.began.get_or_insert(now);
        if self.to != hole {
            let here = self.now.map_or(self.to, |then| {
                between(self.from, self.to, self.progress(then))
            });
            self.from = here;
            self.to = hole;
            self.since = Some(now);
        }
        self.now = Some(now);
        let settled = self.progress(now) >= 1.0;
        let up = self
            .began
            .is_some_and(|began| now.duration_since(began) >= GLIDE);
        !(settled && up)
    }

    /// The hole to draw, and how far up the veil is (0 to 1): `hole` as
    /// asked, until a frame has seen it.
    pub(crate) fn shown(&self, hole: Option<iced::Rectangle>) -> (Option<iced::Rectangle>, f32) {
        let Some(now) = self.now.filter(|_| self.to == hole) else {
            return (hole, 1.0);
        };
        let shade = self.began.map_or(1.0, |began| {
            eased(now.duration_since(began).as_secs_f32() / GLIDE.as_secs_f32())
        });
        (between(self.from, self.to, self.progress(now)), shade)
    }
}

/// Canvas that dims the window except what a step lights and outlines it —
/// the spotlight: what the step shows, and what opens it.
struct Spotlight {
    hole: Hole,
    from: Hole,
}

/// The two lights on their way.
#[derive(Debug, Default)]
struct Beams {
    hole: Glide,
    from: Glide,
}

/// How far the accent outline stands outside what it frames, so as never
/// to cover it, and how round it is.
const OUTLINE_PAD: f32 = 2.5;
const OUTLINE_RADIUS: f32 = 8.0;

impl iced::widget::canvas::Program<Message> for Spotlight {
    type State = Beams;

    /// Each frame: a hole moved, it glides there from where it is drawn
    /// now; and a frame asked for while either is on its way.
    fn update(
        &self,
        beams: &mut Beams,
        event: &iced::widget::canvas::Event,
        _bounds: iced::Rectangle,
        _cursor: iced::advanced::mouse::Cursor,
    ) -> Option<iced::widget::canvas::Action<Message>> {
        let iced::Event::Window(iced::window::Event::RedrawRequested(now)) = event else {
            return None;
        };
        // One not drawn yet is waited for where the light is: its first
        // frame asks for the next (`seen`).
        let hole = self.hole.now().unwrap_or(beams.hole.to);
        let from = self.from.now().unwrap_or(beams.from.to);
        let on_its_way = beams.hole.frame(hole, *now) | beams.from.frame(from, *now);
        on_its_way.then(iced::widget::canvas::Action::request_redraw)
    }

    fn draw(
        &self,
        beams: &Beams,
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: iced::Rectangle,
        _cursor: iced::advanced::mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        use iced::widget::canvas::{Frame, Path, Stroke};
        let mut frame = Frame::new(renderer, bounds.size());
        let (hole, shade) = beams.hole.shown(self.hole.now().unwrap_or(beams.hole.to));
        let (from, _) = beams.from.shown(self.from.now().unwrap_or(beams.from.to));
        let dim = theme::scrim(0.6 * shade);
        let pt = iced::Point::new;
        let sz = iced::Size::new;
        let w = bounds.width;
        let h = bounds.height;

        // Dim the window, its corners rounded as the window's are (so
        // they stay clear), all but the holes — the second left as it is
        // where it lies over the first, which is lit already.
        let apart = from.filter(|from| hole.is_none_or(|hole| !hole.intersects(from)));
        let veil = Path::new(|p| {
            p.rounded_rectangle(pt(0.0, 0.0), sz(w, h), theme::window_corners().into());
            for r in [hole, apart].into_iter().flatten() {
                p.rounded_rectangle(pt(r.x, r.y), sz(r.width, r.height), OUTLINE_RADIUS.into());
            }
        });
        frame.fill(
            &veil,
            iced::widget::canvas::Fill {
                style: iced::widget::canvas::Style::Solid(dim),
                rule: iced::widget::canvas::fill::Rule::EvenOdd,
            },
        );
        // A part of what is lit is what the step points at: it is framed,
        // and the rest lit to read it by. Two frames, one in the other,
        // pointed at neither.
        let inside = |part: &iced::Rectangle, all: &iced::Rectangle| {
            part.x >= all.x
                && part.y >= all.y
                && part.x + part.width <= all.x + all.width
                && part.y + part.height <= all.y + all.height
        };
        let framed = hole.filter(|hole| from.is_none_or(|from| !inside(&from, hole)));
        for r in [framed, from].into_iter().flatten() {
            // Nothing to frame where the whole window is lit.
            if r.width >= w && r.height >= h {
                continue;
            }
            let ox = (r.x - OUTLINE_PAD).max(1.0);
            let oy = (r.y - OUTLINE_PAD).max(1.0);
            let ow = ((r.x + r.width + OUTLINE_PAD).min(w - 1.0) - ox).max(0.0);
            let oh = ((r.y + r.height + OUTLINE_PAD).min(h - 1.0) - oy).max(0.0);
            let outline = Path::rounded_rectangle(pt(ox, oy), sz(ow, oh), OUTLINE_RADIUS.into());
            frame.stroke(
                &outline,
                Stroke::default()
                    .with_color(theme::accent())
                    .with_width(2.0),
            );
        }
        vec![frame.into_geometry()]
    }
}

/// The room inside the tour's card, round what it says.
const CARD_PAD: f32 = 18.0;

pub(crate) fn tutorial_overlay(app: &App) -> Element<'_, Message> {
    let Some(step_i) = app.tutorial else {
        return slot();
    };
    let script = steps(app);
    let total = script.len();
    let Some(step) = script.get(step_i) else {
        return slot();
    };

    // The callout card: its chapter and how far along · title · body ·
    // controls.
    let chapter: Element<'_, Message> = match step.chapter.title() {
        // On the count's baseline, at the row's other end.
        Some(title) => super::chrome::level_text(crate::i18n::lookup(title).to_string(), ts::SMALL)
            .color(theme::accent())
            .into(),
        None => slot(),
    };
    let count = super::chrome::level_text(super::chrome::nth_of(step_i + 1, total), ts::SMALL)
        .color(theme::dim());
    // In the middle with nothing lit, it has the window's width; else it
    // stands over the sidebar, or beside it where that is what is lit.
    let middle = step.anchor == Anchor::Center;
    let card_w = if middle {
        TUTORIAL_CARD_W
    } else {
        crate::app::tutorial::TOUR_SIDEBAR_W - 2.0 * CARD_EDGE
    };
    let progress = column![
        row![chapter, space().width(Fill), count].align_y(iced::Center),
        chapter_bars(&script, step_i, card_w - 2.0 * CARD_PAD),
    ]
    .spacing(2);
    let title = text(step.title.clone()).size(ts::TITLE).color(theme::fg());
    let body = text(step.body.clone())
        .size(ts::BASE)
        .color(theme::fg_muted())
        .wrapping(Wrapping::Word);

    let back: Element<'_, Message> = if step_i > 0 {
        button(text(tr!("Back")).size(ts::BODY))
            .style(theme::toolbar_button)
            .padding([4, 12])
            .on_press(super::heard::said(
                tr!("Back"),
                Message::Tutorial(TutorialMsg::Step(-1)),
            ))
            .into()
    } else {
        slot()
    };
    let last = step_i + 1 == total;
    let next_label = if last { tr!("Done") } else { tr!("Next") };
    let next = button(text(next_label).size(ts::BODY))
        .style(theme::primary_button)
        .padding([4, 16])
        .on_press(super::heard::said(
            next_label,
            Message::Tutorial(TutorialMsg::Step(1)),
        ));
    // "Skip Tour" is the subtle exit, kept left and muted. Small horizontal
    // padding so its text lines up with the title/body above it, rather than
    // sitting indented by a wider button's internal padding.
    let skip = button(text(tr!("Skip Tour")).size(ts::BODY).color(theme::dim()))
        .style(theme::toolbar_button)
        .padding([4, 6])
        .on_press(super::heard::said(
            tr!("Skip Tour"),
            Message::Tutorial(TutorialMsg::Exit),
        ));

    // Back and Next form the primary control group on the right; Skip sits on the
    // left. On the last step Next reads "Done".
    let controls = row![back, next].spacing(8).align_y(iced::Center);
    let card = container(
        column![
            progress,
            title,
            body,
            // (At its end there is nothing left to skip.)
            row![(!last).then_some(skip), space().width(Fill), controls].align_y(iced::Center),
        ]
        .spacing(12),
    )
    .width(card_w)
    .padding(CARD_PAD)
    .style(theme::modal_panel);

    // At the window's foot over the sidebar, clear of what is lit, its Next
    // in one place from step to step; beside the sidebar where that is what
    // is lit. It went next to each region, over the page or the code it was
    // about, and its Next with it.
    use iced::alignment::{Horizontal, Vertical};
    let left = if step.anchor == Anchor::Sidebar {
        app.sidebar_width + CARD_GAP
    } else {
        CARD_EDGE
    };
    let (ax, ay, pad) = if middle {
        (Horizontal::Center, Vertical::Center, Padding::ZERO)
    } else {
        (
            Horizontal::Left,
            Vertical::Bottom,
            Padding {
                bottom: STATUSBAR_H + CARD_EDGE,
                left,
                ..Padding::ZERO
            },
        )
    };

    let spotlight = iced::widget::canvas::Canvas::new(Spotlight {
        hole: hole_of(app, step.anchor),
        from: step.from.map_or(Hole::None, |from| hole_of(app, from)),
    })
    .width(Fill)
    .height(Fill);

    // The card slides to each step's place, as the spotlight glides there.
    // What is under it has no code of Jump Mode's.
    let card_layer = container(slide(super::jump::cover(opaque(card))))
        .width(Fill)
        .height(Fill)
        .align_x(ax)
        .align_y(ay)
        .padding(pad);

    // Block clicks to the app while the tour runs; clicking the dimmed backdrop
    // does nothing (leaving is via Skip / Done), so a stray click can't drop it.
    opaque(mouse_area(stack![spotlight, card_layer]).on_press(Message::Noop))
}

/// How far along the tour is, as a thin bar across the card, `width` wide,
/// with a part for each chapter, as long as the chapter is: filled as its
/// steps are seen, named when pointed at, and pressed to go to its first —
/// a reader who knows the rest goes straight to what is new to them.
fn chapter_bars<'a>(script: &[TutStep], at: usize, width: f32) -> Element<'a, Message> {
    /// Between two parts; and over and under them, to press them by.
    const GAP: f32 = 3.0;
    const REACH: f32 = 6.0;
    let found = chapters(script);
    let room = width - GAP * found.len().saturating_sub(1) as f32;
    let parts = found.into_iter().map(|(chapter, first, many)| {
        let length = room * many as f32 / script.len() as f32;
        let seen = (at + 1).saturating_sub(first).min(many) as f32;
        let bar = super::meter::eased_bar(
            seen / many as f32,
            length,
            3.0,
            theme::progress,
            super::meter::PROGRESS,
        );
        let name = match chapter {
            Chapter::Welcome => tr!("Welcome to Clew"),
            Chapter::Done => tr!("Your Turn"),
            chapter => crate::i18n::lookup(chapter.title().unwrap_or_default()),
        };
        // On its first step already, a press would change nothing.
        let go = (at != first)
            .then(|| super::heard::said(name, Message::Tutorial(TutorialMsg::GoTo(first))));
        let part = button(bar)
            .style(|_, _| iced::widget::button::Style::default())
            .padding([REACH, 0.0])
            .on_press_maybe(go);
        super::toolbar::tip_at(part, name, None, iced::widget::tooltip::Position::Top)
    });
    Row::with_children(parts).spacing(GAP).into()
}

/// Whether a step of the sheet before the tour failed — its model could
/// not be reached, Tea Shop could not be made ready — and is said in the
/// colour failures are said in.
pub(crate) fn step_failed(
    app: &App,
    prep: &crate::app::tutorial::TourPrep,
    need: crate::app::tutorial::Need,
) -> bool {
    use crate::app::state::ConnectionTest;
    use crate::app::tutorial::Need;
    match need {
        Need::Model => {
            app.llm_available && matches!(app.model_check.result, ConnectionTest::Failed(_))
        }
        Need::Server => matches!(prep.sample, Some(Err(_))),
        Need::Embeddings => false,
    }
}

/// The sheet before the tour (see `crate::app::tutorial::TourPrep`): what
/// the tour needs, one step at a time — the step it is on lit and its
/// button the one to press, a step done ticked — and Start the Tour once
/// what it cannot do without is there. A step is its name and its buttons:
/// a line under the name only for what the reader has to know — why it
/// failed, what starting sets up and spends. (Each had a sentence on what
/// it was for or that it was "All set.", under two more on the tour.)
pub(crate) fn tour_prep_sheet<'a>(
    app: &'a App,
    prep: &'a crate::app::tutorial::TourPrep,
) -> Element<'a, Message> {
    use super::chrome::{Backdrop, CONFIRM_PAD, DIALOG_W, Placement, modal};
    use crate::app::tutorial::Need;
    let current = prep.current(app);
    let sample = prep.sample.as_ref();

    let header = row![
        text(tr!("Before the Tour"))
            .size(ts::TITLE)
            .color(theme::fg()),
        space().width(Fill),
        super::chrome::close_button_saying(
            super::heard::said(tr!("Not Now"), Message::Tutorial(TutorialMsg::PrepClose)),
            tr!("Not Now"),
        ),
    ]
    .align_y(iced::Center);

    // One step: its marker (a tick when done, its number lit when it is
    // the one to do, else dim), its name — with a word beside it for what
    // it is or how it stands ("Optional", "Checking…") — a line where one
    // is needed, and its buttons.
    // A model is ticked once it answered: a key alone is checked first.
    use crate::app::state::ConnectionTest;
    let tested = &app.model_check.result;
    let model_ok = prep.met(app, Need::Model);
    let step = |number: usize,
                need: Need,
                name: &'a str,
                beside: Option<&'a str>,
                about: Option<String>,
                actions: Vec<Element<'a, Message>>|
     -> Element<'a, Message> {
        let done = prep.met(app, need);
        let on = current == Some(need);
        // Tea Shop ready, with a model to explain it: what is ready is a
        // spend the tour starts, not a thing done — ticked quietly, where
        // a green tick read "nothing to think about". (All of it explained
        // already, there is nothing to think about.)
        let spends = need == Need::Server
            && app.llm_available
            && !matches!(sample, Some(Ok((_, census))) if census.calls == Some(0));
        let marker: Element<'a, Message> = if done && spends {
            container(glyph::icon(Glyph::Check, theme::fg_muted(), 12.0))
                .center(22)
                .style(|_: &iced::Theme| container::Style {
                    border: iced::border::rounded(11)
                        .width(1.0)
                        .color(theme::hairline()),
                    ..container::Style::default()
                })
                .into()
        } else if done {
            container(glyph::icon(Glyph::Check, theme::bg(), 12.0))
                .center(22)
                .style(|_: &iced::Theme| container::Style {
                    background: Some(theme::success().into()),
                    border: iced::border::rounded(11),
                    ..container::Style::default()
                })
                .into()
        } else {
            container(text(number.to_string()).size(ts::SMALL).color(if on {
                theme::bg()
            } else {
                theme::dim()
            }))
            .center(22)
            .style(move |_: &iced::Theme| container::Style {
                background: on.then(|| theme::accent().into()),
                border: iced::border::rounded(11)
                    .width(if on { 0.0 } else { 1.0 })
                    .color(theme::hairline()),
                ..container::Style::default()
            })
            .into()
        };
        let mut title = row![text(name).size(ts::EMPHASIS).color(if done || on {
            theme::fg()
        } else {
            theme::fg_muted()
        })]
        .spacing(8)
        .align_y(iced::Center);
        if let Some(beside) = beside {
            title = title.push(text(beside).size(ts::SMALL).color(theme::dim()));
        }
        // A step that failed says so in the colour failures are said in:
        // "Couldn't reach …" stood in the grey of the help beside it, where
        // Settings says the same in red.
        let failed = step_failed(app, prep, need);
        let mut lines = column![title].spacing(4);
        if let Some(about) = about {
            lines = lines.push(
                text(about)
                    .size(ts::BODY)
                    .color(if failed {
                        theme::danger()
                    } else {
                        theme::fg_muted()
                    })
                    .wrapping(Wrapping::Word),
            );
        }
        if !done && !actions.is_empty() {
            lines = lines.push(row(actions).spacing(8).padding(Padding {
                top: 4.0,
                ..Padding::ZERO
            }));
        }
        row![marker, lines.width(Fill)].spacing(14).into()
    };
    // A step's button: quiet, lit step or not — the sheet's primary is
    // Start the tour at its foot, and the step to do is lit by its number.
    // The lit one filled read as a second primary, and "Add an API Key…"
    // looked one way here and another on the project's sheet.
    let action = |label: &'a str, msg: Message| -> Element<'a, Message> {
        button(text(label).size(ts::BODY))
            .style(theme::secondary_button)
            .padding([4, 12])
            .on_press(super::heard::said(label, msg))
            .into()
    };

    // Ticked only once the model answered: with a key and a provider that
    // could not be reached it was said all set, and the tour then set up
    // some 45 calls that failed. Why it could not be reached is the one
    // thing said under it; that it is being asked, beside its name — a line
    // of it came and went under the name and moved the buttons pressed.
    let model = match (app.llm_available, tested) {
        (true, ConnectionTest::Failed(why)) => Some(why.said()),
        _ => None,
    };
    let checking = (app.llm_available && matches!(tested, ConnectionTest::Testing(_)))
        .then_some(tr!("Checking…"));
    // Semantic search, said to be the reader's to leave out while it is
    // still to choose, and left out once it was.
    let embeddings = if app.embed_available {
        None
    } else if prep.skip_embeddings {
        Some(tr!("Skipped"))
    } else {
        Some(tr!("Optional"))
    };
    let shop = match sample {
        None => Some(tr!("Getting ready…").to_string()),
        Some(Err(e)) => Some(e.clone()),
        Some(Ok((_, census))) => tea_shop_line(
            census,
            app.llm_available,
            census
                .calls
                .and_then(|n| app.tour_estimate(n, census.nodes)),
        ),
    };

    let steps = column![
        step(
            1,
            Need::Model,
            tr!("A Language Model"),
            checking,
            model,
            if app.llm_available && !model_ok {
                // One tiny call, as Settings' Test connection makes; and
                // the settings it may be about.
                vec![
                    super::form::ai_action(
                        tr!("Test Connection"),
                        (!matches!(tested, ConnectionTest::Testing(_)))
                            .then_some(Message::Settings(SettingsMsg::TestSavedConnection)),
                    )
                    .into(),
                    button(text(tr!("Settings…")).size(ts::BODY))
                        .style(theme::toolbar_button)
                        .padding([4, 12])
                        .on_press(super::heard::said(
                            tr!("Settings…"),
                            Message::Tutorial(TutorialMsg::SetUp(
                                crate::SettingsPage::LanguageModel,
                            )),
                        ))
                        .into(),
                ]
            } else {
                vec![action(
                    tr!("Add an API Key…"),
                    Message::Tutorial(TutorialMsg::SetUp(crate::SettingsPage::LanguageModel)),
                )]
            },
        ),
        step(
            2,
            Need::Embeddings,
            tr!("Semantic Search"),
            embeddings,
            None,
            vec![
                action(
                    tr!("Set Up…"),
                    Message::Tutorial(TutorialMsg::SetUp(crate::SettingsPage::Embeddings)),
                ),
                button(text(tr!("Skip")).size(ts::BODY))
                    .style(theme::toolbar_button)
                    .padding([4, 12])
                    .on_press(super::heard::said(
                        tr!("Skip"),
                        Message::Tutorial(TutorialMsg::SkipEmbeddings),
                    ))
                    .into(),
            ],
        ),
        step(
            3,
            Need::Server,
            tr!("Tea Shop"),
            // What it is, where two sentences over the steps said so.
            Some(tr!("Sample Project")),
            shop,
            if matches!(sample, Some(Err(_))) {
                vec![
                    button(text(tr!("Try Again")).size(ts::BODY))
                        .style(theme::toolbar_button)
                        .padding([4, 12])
                        .on_press(super::heard::said(
                            tr!("Try Again"),
                            Message::Tutorial(TutorialMsg::RetrySample),
                        ))
                        .into(),
                ]
            } else {
                Vec::new()
            },
        ),
    ]
    .spacing(18);

    let ready = prep.ready(app);
    // The tour explains Tea Shop with the model: marked as what spends AI
    // calls, as every such control is.
    let start = button(super::toolbar::ai_words(
        tr!("Start the Tour"),
        ts::BASE,
        super::toolbar::ai_button_ink(ready),
    ))
    .style(theme::primary_button)
    .padding([6, 16])
    .on_press_maybe(
        ready
            .then(|| super::heard::said(tr!("Start the Tour"), Message::Tutorial(TutorialMsg::Go))),
    );
    let start: Element<'_, Message> = start.into();
    let not_now = button(text(tr!("Not Now")).size(ts::BASE))
        .style(theme::toolbar_button)
        .padding([6, 16])
        .on_press(super::heard::said(
            tr!("Not Now"),
            Message::Tutorial(TutorialMsg::PrepClose),
        ));

    let panel = container(
        column![
            header,
            steps,
            row![space().width(Fill), not_now, start]
                .spacing(10)
                .align_y(iced::Center),
        ]
        .spacing(18),
    )
    .width(DIALOG_W)
    .padding(CONFIRM_PAD)
    .style(theme::modal_panel);
    modal(panel, Placement::Center, Backdrop::Dim(None))
}

/// What the tour's step for its sample, Tea Shop, says once the sample is
/// looked at, or nothing: what starting the tour sets up (a language server
/// to fetch, as the project's own sheet lists it) and, with a model to
/// explain it with, what explaining it and the pages the tour opens spend
/// — each on a line. A server
/// that is ready and a sample all explained are not said: nothing starts.
/// With no model, the step above it, the model's, says so.
pub(crate) fn tea_shop_line(
    census: &crate::app::setup::Census,
    llm_available: bool,
    estimate: Option<crate::app::usage::Estimate>,
) -> Option<String> {
    let servers =
        (!census.servers.is_empty()).then(|| crate::app::setup::servers_line(&census.servers));
    // What explaining it takes, as the project's sheet says it: the calls,
    // their tokens and their money.
    let calls = match (llm_available, census.calls, estimate) {
        (false, _, _) | (true, Some(0), _) => None,
        (true, Some(n), Some(e)) => Some(
            e.figures(crate::app::setup::calls_in_all(n) + crate::app::tutorial::PAGES_WRITTEN),
        ),
        (true, calls, _) => Some(crate::app::setup::explain_line(
            true,
            Some(calls.map(|n| n + crate::app::tutorial::PAGES_WRITTEN)),
        )),
    };
    match (servers, calls) {
        (Some(servers), Some(calls)) => Some(format!("{servers}\n{calls}")),
        (servers, calls) => servers.or(calls),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// Tea Shop's step says what its server takes — and, with no model to
    /// explain it with, nothing of a key: the model's step says so. A server
    /// that is ready and a sample all explained say nothing.
    #[test]
    fn tea_shops_step_says_what_starting_takes() {
        use crate::app::setup::{Census, Fetch, SetupServer};
        let census = Census {
            servers: vec![SetupServer {
                language: "python".into(),
                name: "pyright".into(),
                fetch: Fetch::Download,
                builds: false,
            }],
            calls: Some(12),
            left: None,
            nodes: 0,
        };
        let without = tea_shop_line(&census, false, None).expect("its server");
        assert_eq!(without, "pyright: download");
        // With an estimate, the calls, their tokens and their money, as the
        // project's sheet says them, on a line of their own.
        let estimate = crate::app::usage::Estimate {
            tokens: 20_400,
            cost: Some(0.0123),
            from_history: false,
        };
        let priced = tea_shop_line(&census, true, Some(estimate)).expect("both");
        assert_eq!(
            priced,
            format!("pyright: download\n{}", estimate.figures(15))
        );
        assert!(!priced.contains("semantic index"), "{priced}");
        // Nothing to fetch, nothing to explain: nothing said.
        let ready = Census {
            servers: Vec::new(),
            calls: Some(0),
            left: None,
            nodes: 0,
        };
        assert_eq!(tea_shop_line(&ready, true, None), None);
        assert_eq!(tea_shop_line(&ready, false, None), None);
        let to_explain = Census {
            calls: Some(12),
            ..ready
        };
        assert_eq!(
            tea_shop_line(&to_explain, true, Some(estimate)),
            Some(estimate.figures(15))
        );
    }

    fn rect(x: f32, y: f32, w: f32, h: f32) -> iced::Rectangle {
        iced::Rectangle {
            x,
            y,
            width: w,
            height: h,
        }
    }

    /// The spotlight's veil comes up as the tour begins; a hole opens out
    /// of its own middle, glides from one step's region to the next and
    /// closes into its middle again — frames asked for while it moves,
    /// none once it is there.
    #[test]
    fn the_spotlight_glides_from_step_to_step_and_settles() {
        let t0 = Instant::now();
        let ms = |n: u64| t0 + Duration::from_millis(n);
        let mut glide = Glide::default();

        // The welcome: no hole, the veil coming up.
        assert!(glide.frame(None, ms(0)));
        let (hole, shade) = glide.shown(None);
        assert_eq!((hole, shade), (None, 0.0));
        assert!(!glide.frame(None, ms(400)), "up, and still: no frames");
        assert_eq!(glide.shown(None), (None, 1.0));

        // A hole opens out of its middle.
        let a = rect(100.0, 100.0, 200.0, 100.0);
        assert!(glide.frame(Some(a), ms(500)));
        let opening = glide.shown(Some(a)).0.unwrap();
        assert_eq!((opening.center_x(), opening.width), (200.0, 0.0));
        assert!(glide.frame(Some(a), ms(600)));
        let opened = glide.shown(Some(a)).0.unwrap();
        assert!(opened.width > 100.0 && opened.width < 200.0, "{opened:?}");
        assert!(!glide.frame(Some(a), ms(900)));
        assert_eq!(glide.shown(Some(a)).0, Some(a));

        // On to the next region: from this one, not from nowhere.
        let b = rect(500.0, 300.0, 40.0, 40.0);
        assert!(glide.frame(Some(b), ms(1000)));
        assert_eq!(glide.shown(Some(b)).0, Some(a));
        assert!(glide.frame(Some(b), ms(1100)));
        let on_the_way = glide.shown(Some(b)).0.unwrap();
        assert!(on_the_way.x > a.x && on_the_way.x < b.x, "{on_the_way:?}");
        assert!(!glide.frame(Some(b), ms(1400)));
        assert_eq!(glide.shown(Some(b)).0, Some(b));

        // A hole not yet seen by a frame is drawn where it is asked.
        assert_eq!(glide.shown(Some(a)), (Some(a), 1.0));

        // Back to no hole: it closes into its middle, then is gone.
        assert!(glide.frame(None, ms(2000)));
        assert!(glide.frame(None, ms(2100)));
        let closing = glide.shown(None).0.unwrap();
        assert!(closing.width < b.width && closing.center_x() == b.center_x());
        assert!(!glide.frame(None, ms(2400)));
        assert_eq!(glide.shown(None).0, None);
    }
}
