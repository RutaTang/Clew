//! A plugin's chart (`clew_plugin::runtime::Chart`): how one number went, as
//! bars across the page. Under the pointer, a bar says what it stands for.

use iced::advanced::mouse::Cursor;
use iced::widget::canvas::{self, Action, Frame, Geometry, Path, Text};
use iced::{Color, Element, Fill, Pixels, Point, Rectangle, Size};

use clew_plugin::runtime::Bar;

use super::*;

/// The room over the bars where the one under the pointer says itself, and
/// the bars' own.
const SAID: f32 = 18.0;
const BARS: f32 = 52.0;
/// The most a bar is wide, and the most from one to the next: a few bars
/// are a few bars, not a wall.
const WIDEST: f32 = 32.0;
const FARTHEST: f32 = 140.0;

/// `bars`, in `color`.
pub(super) fn bars(bars: &[Bar], color: Color) -> Element<'_, Message> {
    let most = bars.iter().map(|b| b.value).fold(0.0, f64::max);
    iced::widget::canvas(Bars { bars, most, color })
        .width(Fill)
        .height(SAID + BARS)
        .into()
}

struct Bars<'a> {
    bars: &'a [Bar],
    most: f64,
    color: Color,
}

impl Bars<'_> {
    /// How wide a bar and the gap after it are together, where `width` is
    /// there for all.
    fn step(&self, width: f32) -> f32 {
        (width / self.bars.len().max(1) as f32).min(FARTHEST)
    }

    /// How wide a bar is, `step` from the next.
    fn wide(step: f32) -> f32 {
        let gap = if step > 6.0 { 2.0 } else { step * 0.25 };
        (step - gap).min(WIDEST)
    }

    /// The bar under the pointer.
    fn under(&self, bounds: Rectangle, cursor: Cursor) -> Option<usize> {
        let at = cursor.position_in(bounds)?;
        let n = (at.x / self.step(bounds.width)) as usize;
        (n < self.bars.len()).then_some(n)
    }
}

/// A bar's value as it is read: whole where it is, else to one place.
fn value_words(value: f64) -> String {
    match value.fract() == 0.0 && value < 1e15 {
        true => super::docs_stats::fmt_thousands(value as usize),
        false => format!("{value:.1}"),
    }
}

impl canvas::Program<Message> for Bars<'_> {
    /// The bar the pointer was on as it was last drawn.
    type State = Option<usize>;

    fn update(
        &self,
        state: &mut Self::State,
        _event: &canvas::Event,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> Option<Action<Message>> {
        let under = self.under(bounds, cursor);
        (std::mem::replace(state, under) != under).then(Action::request_redraw)
    }

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let step = self.step(bounds.width);
        let wide = Self::wide(step);
        let under = self.under(bounds, cursor);
        // What they stand on, for one of nothing to be seen as that.
        let foot = Path::rectangle(
            Point::new(0.0, SAID + BARS - 1.0),
            Size::new(bounds.width, 1.0),
        );
        frame.fill(&foot, theme::hairline());
        for (n, bar) in self.bars.iter().enumerate() {
            let part = if self.most > 0.0 {
                bar.value / self.most
            } else {
                0.0
            };
            // Something is never drawn as nothing.
            let least = if bar.value > 0.0 { 2.0 } else { 0.0 };
            let height = (part as f32 * BARS).max(least);
            let at = Point::new(n as f32 * step, SAID + BARS - height);
            let body = Path::rounded_rectangle(
                at,
                Size::new(wide, height),
                iced::border::top(1.5_f32.min(height)),
            );
            let strength = if under == Some(n) { 1.0 } else { 0.55 };
            frame.fill(&body, theme::with_alpha(self.color, strength));
        }
        if let Some(n) = under {
            let bar = &self.bars[n];
            let right = n as f32 * step > bounds.width / 2.0;
            let x = n as f32 * step + if right { wide } else { 0.0 };
            frame.fill_text(Text {
                content: format!("{}  {}", bar.label, value_words(bar.value)),
                position: Point::new(x, 0.0),
                color: theme::fg_muted(),
                size: Pixels(ts::SMALL),
                font: crate::fonts::UI,
                align_x: match right {
                    true => iced::advanced::text::Alignment::Right,
                    false => iced::advanced::text::Alignment::Left,
                },
                ..Text::default()
            });
        }
        vec![frame.into_geometry()]
    }
}
