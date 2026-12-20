//! A plugin's profile (`clew_plugin::runtime::Profile`): how much stands at
//! each level of a scale that runs up its right side — what the holders of a
//! stock paid, at the prices of the chart beside it. What stands over the
//! level now is in one colour, what stands under it in another.

use iced::advanced::mouse::{self, Cursor};
use iced::widget::canvas::{self, Action, Frame, Geometry, Path, Text};
use iced::{Element, Fill, Point, Rectangle, Size};

use clew_plugin::runtime::{Ink, Profile};

use super::layered::Layered;
use super::plot::{dashes, number_words, part_of, tag, words_in};
use super::plugins::ink_mark;
use super::steady::width_of;
use super::*;

const AXIS_PAD: f32 = 7.0;
/// How near the scale's numbers are to each other at the least.
const APART: f32 = 34.0;
pub(super) const USUAL: f32 = 260.0;
/// The least part of the longest bar that is drawn.
const LEAST: f64 = 0.004;
/// The least it is drawn in: in less there is no scale to read.
const LEAST_TALL: f32 = 40.0;

/// `profile`, what is said of it over it.
pub(super) fn profile(profile: &Profile) -> Element<'_, Message> {
    let drawn = Layered::new(Levels { profile }).usual(USUAL);
    if profile.facts.is_empty() {
        return drawn.into();
    }
    iced::widget::column![super::figure::facts(&profile.facts), drawn]
        .spacing(8)
        .width(Fill)
        .into()
}

struct Levels<'a> {
    profile: &'a Profile,
}

/// Where the levels are: the lowest and the highest, half of one's room past
/// either, and how wide the bars have it.
struct Scale {
    low: f64,
    high: f64,
    width: f32,
    height: f32,
    most: f64,
}

impl Scale {
    fn y(&self, level: f64) -> f32 {
        let part = part_of(level, self.low, self.high);
        self.height - 4.0 - part * (self.height - 8.0)
    }
}

impl Levels<'_> {
    /// How far one level is from the next.
    fn step(&self) -> f64 {
        let levels: Vec<f64> = self.profile.steps.iter().map(|s| s.level).collect();
        let apart = levels.windows(2).map(|p| (p[1] - p[0]).abs());
        let least = apart.filter(|a| *a > 0.0).fold(f64::MAX, f64::min);
        if least == f64::MAX { 1.0 } else { least }
    }

    /// The level it is at, where that is known.
    fn now(&self) -> Option<f64> {
        Some(self.profile.now).filter(|now| now.is_finite())
    }

    /// The colour of what stands at `level`: that of neither side where it is
    /// not known which it is on.
    fn ink(&self, level: f64) -> Ink {
        match self.now() {
            Some(now) if level > now => self.profile.above,
            Some(_) => self.profile.below,
            None => Ink::Quiet,
        }
    }

    fn scale(&self, size: Size) -> Option<Scale> {
        if size.height < LEAST_TALL {
            return None;
        }
        let most = self.profile.steps.iter().map(|s| s.amount);
        let most = most.filter(|a| a.is_finite()).fold(0.0, f64::max);
        // From the lowest level anything to speak of stands at to the
        // highest: a price someone once paid, far from all the others, left
        // most of the scale empty.
        let held = self
            .profile
            .steps
            .iter()
            .filter(|s| s.amount > most * LEAST);
        let held: Vec<f64> = held.map(|s| s.level).chain([self.profile.now]).collect();
        let held = || held.iter().copied().filter(|l| l.is_finite());
        let low = held().fold(f64::MAX, f64::min);
        let high = held().fold(f64::MIN, f64::max);
        if low > high || most <= 0.0 {
            return None;
        }
        // Of one level far up, half of one's room is lost in it.
        let half = (self.step() / 2.0).max(low.abs().max(high.abs()) * 1e-9);
        let (low, high) = (low - half, high + half);
        let places = self.profile.decimals as usize;
        let widest = [low, high, self.now().unwrap_or(high)]
            .map(|v| super::steady::widest_figure(&number_words(v, places, "")))
            .iter()
            .map(|w| width_of(w, ts::CAPTION, crate::fonts::UI_MEDIUM))
            .fold(0.0, f32::max);
        Some(Scale {
            low,
            high,
            width: (size.width - widest - 2.0 * AXIS_PAD).max(1.0),
            height: size.height,
            most,
        })
    }

    /// The level at `y`, by its place.
    fn level(&self, scale: &Scale, y: f32) -> Option<usize> {
        let away = |n: &usize| (scale.y(self.profile.steps[*n].level) - y).abs();
        let on = |n: &usize| (scale.low..=scale.high).contains(&self.profile.steps[*n].level);
        (0..self.profile.steps.len())
            .filter(on)
            .min_by(|a, b| away(a).total_cmp(&away(b)))
    }
}

impl canvas::Program<Message> for Levels<'_> {
    /// The level under the pointer, as last drawn.
    type State = Option<usize>;

    fn update(
        &self,
        state: &mut Self::State,
        _event: &canvas::Event,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> Option<Action<Message>> {
        let over = cursor.position_in(bounds).and_then(|at| {
            let scale = self.scale(bounds.size())?;
            self.level(&scale, at.y)
        });
        (std::mem::replace(state, over) != over).then(Action::request_redraw)
    }

    fn draw(
        &self,
        state: &Self::State,
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: Rectangle,
        _cursor: Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let Some(scale) = self.scale(bounds.size()) else {
            return Vec::new();
        };
        let places = self.profile.decimals as usize;
        let room = (scale.height - 8.0) / ((scale.high - scale.low) / self.step()) as f32;
        let thick = match room {
            r if r > 4.0 => r - 1.0,
            r if r > 1.6 => r - 0.5,
            r => r.max(0.8),
        };
        for (n, step) in self.profile.steps.iter().enumerate() {
            let long = (step.amount / scale.most) as f32 * scale.width;
            let held = step.amount > scale.most * LEAST;
            if !held || !(scale.low..=scale.high).contains(&step.level) {
                continue;
            }
            let ink = self.ink(step.level);
            let strength = if *state == Some(n) { 1.0 } else { 0.66 };
            let at = Point::new(0.0, scale.y(step.level) - thick / 2.0);
            let radius = (thick / 2.0).min(1.5);
            let body = Path::rounded_rectangle(
                at,
                Size::new(long.max(0.8), thick),
                iced::border::right(radius),
            );
            frame.fill(&body, theme::with_alpha(ink_mark(ink), strength));
        }
        // Where it is now, and the level under the pointer: the scale's own
        // numbers keep clear of both.
        let now = self.now().map(|now| {
            let y = scale.y(now).clamp(8.0, scale.height - 8.0);
            (now, y)
        });
        let over = state.and_then(|n| self.profile.steps.get(n));
        let over = over.map(|step| (step.level, scale.y(step.level)));
        let most = ((scale.height / APART) as usize).clamp(1, 10);
        let levels = super::plot::ticks(scale.low, scale.high, most, self.profile.decimals);
        let apart = levels.get(1).map_or(1.0, |second| second - levels[0]);
        let round = super::plot::places(apart, self.profile.decimals);
        for level in levels {
            let y = scale.y(level);
            let covers = |tag: Option<(f64, f32)>| tag.is_some_and(|(_, at)| (at - y).abs() < 16.0);
            if covers(now) || covers(over) || y < 6.0 || y > scale.height - 5.0 {
                continue;
            }
            frame.fill_text(Text {
                content: number_words(level, round, ""),
                position: Point::new(scale.width + AXIS_PAD, y),
                align_y: iced::alignment::Vertical::Center,
                ..words_in(theme::dim(), ts::CAPTION)
            });
        }
        if let Some((level, y)) = now {
            let across = y.round() + 0.5;
            dashes(
                &mut frame,
                Point::new(0.0, across),
                Point::new(scale.width, across),
                theme::with_alpha(theme::fg_muted(), 0.8),
            );
            let words = number_words(level, places, "");
            tag(&mut frame, scale.width, y, words, theme::fg_muted());
        }
        if let Some((level, y)) = over
            && now.is_none_or(|(_, now)| (y - now).abs() > 17.0)
        {
            let ink = ink_mark(self.ink(level));
            tag(
                &mut frame,
                scale.width,
                y,
                number_words(level, places, ""),
                ink,
            );
        }
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        _state: &Self::State,
        _bounds: Rectangle,
        _cursor: Cursor,
    ) -> mouse::Interaction {
        mouse::Interaction::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clew_plugin::runtime::ProfileStep;

    fn profile(now: f64, steps: &[(f64, f64)]) -> Profile {
        Profile {
            now,
            steps: steps
                .iter()
                .map(|(level, amount)| ProfileStep {
                    level: *level,
                    amount: *amount,
                })
                .collect(),
            decimals: 2,
            ..Profile::default()
        }
    }

    const ROOM: Size = Size::new(260.0, 300.0);

    /// The scale is of the levels anything to speak of stands at: a crumb
    /// far from the rest does not press them together.
    #[test]
    fn a_crumb_far_off_is_not_on_the_scale() {
        let held = [(10.0, 4.0), (11.0, 6.0), (12.0, 3.0), (90.0, 0.001)];
        let profile = profile(11.5, &held);
        let scale = Levels { profile: &profile }.scale(ROOM).unwrap();
        assert!(scale.low < 10.0 && scale.high > 12.0 && scale.high < 20.0);
        assert!(scale.y(scale.high) < scale.y(scale.low));
        assert!(scale.width > 100.0 && scale.width < ROOM.width);
    }

    #[test]
    fn a_profile_of_nothing_has_no_scale() {
        for steps in [&[][..], &[(10.0, 0.0)], &[(f64::NAN, f64::NAN)]] {
            let profile = profile(f64::NAN, steps);
            assert!(Levels { profile: &profile }.scale(ROOM).is_none());
        }
        // What it stands at now not known, the rest is still drawn: on
        // neither side of it.
        let profile = profile(f64::NAN, &[(10.0, 1.0), (11.0, 2.0)]);
        let levels = Levels { profile: &profile };
        let scale = levels.scale(ROOM).unwrap();
        assert!(scale.low.is_finite() && scale.high.is_finite());
        assert_eq!((levels.now(), levels.ink(11.0)), (None, Ink::Quiet));
        // Nor is there one in the height of a few points.
        for tall in [0.0, 1.0, 12.0, LEAST_TALL - 1.0] {
            assert!(levels.scale(Size::new(260.0, tall)).is_none(), "{tall}");
        }
    }

    /// Of one level, however far up, the scale still has room round it.
    #[test]
    fn a_profile_of_one_level_has_a_scale() {
        for level in [0.0, 12.5, -3e7, 9.1e15, 1e30] {
            let profile = profile(level, &[(level, 1.0)]);
            let scale = Levels { profile: &profile }.scale(ROOM).unwrap();
            let y = scale.y(level);
            assert!((y - ROOM.height / 2.0).abs() < 2.0, "{level}: {y}");
        }
    }
}
