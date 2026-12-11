//! Bars that ease toward what they show, frame by frame: the microphone's
//! level meter ([`level_meter`]), the same bars rippling on their own while
//! what was said is worked out ([`ripple`]), and a bar for a level or for
//! progress ([`eased_bar`]).

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Tree, tree};
use iced::advanced::{Clipboard, Shell, Widget, mouse, renderer};
use iced::{Element, Event, Length, Rectangle, Size};
use std::time::Instant;

use crate::theme;

/// Width of one bar, and of the gap between two.
const BAR: f32 = 2.0;
/// Shortest a bar is drawn, at silence.
const LEAST: f32 = 2.0;
/// How a shown value eases toward the one it is given: the time constants
/// (seconds) it rises and falls with — 0 for at once.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Ease {
    rise: f32,
    fall: f32,
}

/// A sound level: quick to rise, so a word shows as it is said, slower to
/// fall, so the bars sink rather than flicker between syllables.
pub(crate) const LEVEL: Ease = Ease {
    rise: 0.045,
    fall: 0.16,
};

/// Progress: glides forward between the reports that come in batches; a
/// new run's drop back to nothing shows at once.
pub(crate) const PROGRESS: Ease = Ease {
    rise: 0.2,
    fall: 0.0,
};
/// A shown level this close to the heard one has arrived.
const ARRIVED: f32 = 0.002;

/// How loud the microphone hears, as bars in the accent: each of `heights`
/// grown with the `level` (0–1).
///
/// The level is read a few times a second; the meter eases toward each
/// reading frame by frame, asking for frames only until it gets there, so
/// it moves at the display's rate without the whole window being rebuilt
/// for it.
pub(crate) fn level_meter<'a, Message: 'a>(heights: &'a [f32], level: f32) -> Element<'a, Message> {
    Element::new(Meter {
        heights,
        level: share(level),
    })
}

/// The level meter's bars, `heights` tall at most, with a wave travelling
/// through them on its own: what was heard is being worked out. Drawn at
/// the display's rate for as long as it is shown.
pub(crate) fn ripple<'a, Message: 'a>(heights: &'a [f32]) -> Element<'a, Message> {
    Element::new(Ripple { heights })
}

/// A horizontal bar `length` long and `girth` thick, filled to `share`
/// (0–1) in `style`'s colours — the shown fill eased toward `share` as
/// `ease` says, frame by frame, asking for frames only until it is there.
pub(crate) fn eased_bar<'a, Message: 'a>(
    share: f32,
    length: f32,
    girth: f32,
    style: fn(&iced::Theme) -> iced::widget::progress_bar::Style,
    ease: Ease,
) -> Element<'a, Message> {
    Element::new(Bar {
        share: self::share(share),
        length,
        girth,
        style,
        ease,
    })
}

/// `v` as a share, 0–1, and a reading that is no number (one NaN sample
/// from the microphone makes its level NaN) as none. Kept, it never left
/// what the bar showed — eased toward or from, it is NaN again, and never
/// arrives — and a frame was asked for after every frame.
fn share(v: f32) -> f32 {
    if v.is_nan() { 0.0 } else { v.clamp(0.0, 1.0) }
}

struct Meter<'a> {
    heights: &'a [f32],
    level: f32,
}

struct Ripple<'a> {
    heights: &'a [f32],
}

/// When a ripple started, and the frame being drawn.
#[derive(Default)]
struct Rippling {
    since: Option<Instant>,
    now: Option<Instant>,
}

/// How long the wave takes to go through the bars and come round again.
const RIPPLE_PERIOD: f32 = 1.1;
/// How far behind its neighbour on the left each bar is in the wave, as a
/// share of the period.
const RIPPLE_LAG: f32 = 0.11;

/// How tall bar `index` stands `t` seconds into a ripple: from a third of
/// its height to all of it and back, a little after the bar before.
fn ripple_gain(t: f32, index: usize) -> f32 {
    let phase = std::f32::consts::TAU * (t / RIPPLE_PERIOD - index as f32 * RIPPLE_LAG);
    0.3 + 0.7 * (0.5 + 0.5 * phase.sin())
}

struct Bar {
    share: f32,
    length: f32,
    girth: f32,
    style: fn(&iced::Theme) -> iced::widget::progress_bar::Style,
    ease: Ease,
}

/// The level the meter shows, and when it last moved it.
struct Shown {
    level: f32,
    at: Option<Instant>,
}

/// How tall the bars grow at `level`: a third of their height at silence,
/// all of it at the loudest.
fn gain(level: f32) -> f32 {
    0.35 + 0.65 * level
}

/// `shown` moved toward `heard` for `dt` seconds, as `how` says.
fn ease(how: Ease, shown: f32, heard: f32, dt: f32) -> f32 {
    let tau = if heard > shown { how.rise } else { how.fall };
    if tau <= 0.0 {
        return heard;
    }
    let next = shown + (heard - shown) * (1.0 - (-dt / tau).exp());
    if (next - heard).abs() <= ARRIVED {
        heard
    } else {
        next
    }
}

/// One frame of a shown value: eased toward `heard` by the time since the
/// last (one frame's worth after a pause), and a frame asked for while it
/// is not there yet.
fn step<Message>(
    shown: &mut Shown,
    heard: f32,
    how: Ease,
    now: Instant,
    shell: &mut Shell<'_, Message>,
) {
    let dt = shown
        .at
        .map(|at| now.duration_since(at).as_secs_f32())
        .filter(|&gap| gap <= 0.1)
        .unwrap_or(1.0 / 60.0);
    shown.level = ease(how, shown.level, heard, dt);
    if shown.level == heard {
        shown.at = None;
    } else {
        shown.at = Some(now);
        shell.request_redraw();
    }
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Meter<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Shown>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Shown {
            level: 0.0,
            at: None,
        })
    }

    fn size(&self) -> Size<Length> {
        let n = self.heights.len() as f32;
        let tallest = self.heights.iter().copied().fold(0.0_f32, f32::max);
        Size::new(
            Length::Fixed((2.0 * n - 1.0).max(0.0) * BAR),
            Length::Fixed(tallest),
        )
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let size = <Self as Widget<Message, iced::Theme, iced::Renderer>>::size(self);
        layout::atomic(limits, size.width, size.height)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &iced::Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let Event::Window(iced::window::Event::RedrawRequested(now)) = event else {
            return;
        };
        step(
            tree.state.downcast_mut::<Shown>(),
            self.level,
            LEVEL,
            *now,
            shell,
        );
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        _theme: &iced::Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        let bounds = layout.bounds();
        let gain = gain(tree.state.downcast_ref::<Shown>().level);
        let color = theme::accent();
        for (i, &h) in self.heights.iter().enumerate() {
            let height = (h * gain).max(LEAST);
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        x: bounds.x + i as f32 * 2.0 * BAR,
                        y: bounds.center_y() - height / 2.0,
                        width: BAR,
                        height,
                    },
                    border: iced::border::rounded(BAR / 2.0),
                    // Unsnapped: a bar grows by fractions of a pixel, not
                    // in whole-pixel steps.
                    snap: false,
                    ..renderer::Quad::default()
                },
                color,
            );
        }
    }
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Ripple<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Rippling>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Rippling::default())
    }

    fn size(&self) -> Size<Length> {
        let n = self.heights.len() as f32;
        let tallest = self.heights.iter().copied().fold(0.0_f32, f32::max);
        Size::new(
            Length::Fixed((2.0 * n - 1.0).max(0.0) * BAR),
            Length::Fixed(tallest),
        )
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let size = <Self as Widget<Message, iced::Theme, iced::Renderer>>::size(self);
        layout::atomic(limits, size.width, size.height)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &iced::Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let Event::Window(iced::window::Event::RedrawRequested(now)) = event else {
            return;
        };
        let state = tree.state.downcast_mut::<Rippling>();
        state.since.get_or_insert(*now);
        state.now = Some(*now);
        // It moves for as long as it is shown — while the words are worked
        // out, a few seconds.
        shell.request_redraw();
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        _theme: &iced::Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        let bounds = layout.bounds();
        let state = tree.state.downcast_ref::<Rippling>();
        let t = match (state.since, state.now) {
            (Some(since), Some(now)) => now.duration_since(since).as_secs_f32(),
            _ => 0.0,
        };
        let color = theme::accent();
        for (i, &h) in self.heights.iter().enumerate() {
            let height = (h * ripple_gain(t, i)).max(LEAST);
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        x: bounds.x + i as f32 * 2.0 * BAR,
                        y: bounds.center_y() - height / 2.0,
                        width: BAR,
                        height,
                    },
                    border: iced::border::rounded(BAR / 2.0),
                    snap: false,
                    ..renderer::Quad::default()
                },
                color,
            );
        }
    }
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Bar {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Shown>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Shown {
            level: 0.0,
            at: None,
        })
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(self.length), Length::Fixed(self.girth))
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(
            limits,
            Length::Fixed(self.length),
            Length::Fixed(self.girth),
        )
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &iced::Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        if let Event::Window(iced::window::Event::RedrawRequested(now)) = event {
            step(
                tree.state.downcast_mut::<Shown>(),
                self.share,
                self.ease,
                *now,
                shell,
            );
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        let bounds = layout.bounds();
        let style = (self.style)(theme);
        let quad = |bounds| renderer::Quad {
            bounds,
            border: style.border,
            snap: false,
            ..renderer::Quad::default()
        };
        renderer.fill_quad(quad(bounds), style.background);
        let shown = tree.state.downcast_ref::<Shown>().level;
        if shown > 0.0 {
            renderer.fill_quad(
                quad(Rectangle {
                    width: bounds.width * shown,
                    ..bounds
                }),
                style.bar,
            );
        }
    }
}

/// How long the busy icon takes to turn once.
const SPIN_PERIOD: f32 = 1.0;

/// `glyph` in `color`, `size` across, turning: something at work, said by
/// its own icon going round where it stands at rest — no words coming and
/// going beside it to move what is there.
pub(crate) fn spinning<'a, Message: 'a>(
    glyph: crate::glyph::Glyph,
    color: iced::Color,
    size: f32,
) -> Element<'a, Message> {
    turning(crate::glyph::handle(glyph, color), size)
}

/// [`spinning`], of the image `handle`.
pub(crate) fn turning<'a, Message: 'a>(
    handle: iced::widget::svg::Handle,
    size: f32,
) -> Element<'a, Message> {
    Element::new(Spinner { handle, size })
}

/// How large [`working`]'s mark is drawn.
pub(crate) const WORKING: f32 = 13.0;

/// Work under way, said where its result will stand: the app's busy mark
/// (the Refresh glyph turning, in the accent) and no words. "Thinking…",
/// "Reading more…" and their like were each a line of small grey print
/// that told the reader what the app was doing with itself.
pub(crate) fn working<'a, Message: 'a>() -> Element<'a, Message> {
    spinning(crate::glyph::Glyph::Refresh, theme::accent(), WORKING)
}

/// [`working`] at the start of a line `height` tall — the line what is
/// awaited takes the place of, so nothing under it moves as it lands.
pub(crate) fn working_line<'a, Message: 'a>(height: f32) -> Element<'a, Message> {
    iced::widget::container(working())
        .height(height)
        .align_y(iced::Center)
        .into()
}

/// `glyph`, `size` across, standing still in a ring that turns round it:
/// work under way at a control whose own icon cannot turn — lines of text
/// going round say nothing of text. `across` is the room it takes, the
/// glyph in its middle as it stands at rest, and the ring round the middle
/// of the glyph's ink, `ink` away from it. The same under the pointer:
/// it says what runs, and is nothing to press.
pub(crate) fn ringed<'a, Message: 'a>(
    glyph: crate::glyph::Glyph,
    color: iced::Color,
    size: f32,
    ink: iced::Vector,
    across: f32,
) -> Element<'a, Message> {
    Element::new(Ringed {
        ring: crate::glyph::ring(color),
        still: crate::glyph::handle(glyph, color),
        size,
        ink,
        across,
    })
}

struct Ringed {
    ring: iced::widget::svg::Handle,
    still: iced::widget::svg::Handle,
    size: f32,
    ink: iced::Vector,
    across: f32,
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Ringed {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Rippling>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Rippling::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(self.across), Length::Fixed(self.across))
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(
            limits,
            Length::Fixed(self.across),
            Length::Fixed(self.across),
        )
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &iced::Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let Event::Window(iced::window::Event::RedrawRequested(now)) = event else {
            return;
        };
        let state = tree.state.downcast_mut::<Rippling>();
        state.since.get_or_insert(*now);
        state.now = Some(*now);
        // It turns for as long as it is shown: while the work runs.
        shell.request_redraw();
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        _theme: &iced::Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        use iced::advanced::svg::Renderer as _;
        let state = tree.state.downcast_ref::<Rippling>();
        let turned = match (state.since, state.now) {
            (Some(since), Some(now)) => now.duration_since(since).as_secs_f32() / SPIN_PERIOD,
            _ => 0.0,
        };
        let bounds = layout.bounds();
        let centred = |side: f32, by: iced::Vector| Rectangle {
            x: bounds.center_x() - side / 2.0 + by.x,
            y: bounds.center_y() - side / 2.0 + by.y,
            width: side,
            height: side,
        };
        let ring = centred(self.size / crate::glyph::RING_GLYPH, self.ink);
        renderer.draw_svg(
            iced::advanced::svg::Svg::new(self.ring.clone())
                .rotation(iced::Radians(turned.fract() * std::f32::consts::TAU)),
            ring,
            ring.expand(ring.width / 4.0),
        );
        let at = centred(self.size, iced::Vector::ZERO);
        renderer.draw_svg(iced::advanced::svg::Svg::new(self.still.clone()), at, at);
    }
}

struct Spinner {
    handle: iced::widget::svg::Handle,
    size: f32,
}

impl<Message> Widget<Message, iced::Theme, iced::Renderer> for Spinner {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Rippling>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Rippling::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(self.size), Length::Fixed(self.size))
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(limits, Length::Fixed(self.size), Length::Fixed(self.size))
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &iced::Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let Event::Window(iced::window::Event::RedrawRequested(now)) = event else {
            return;
        };
        let state = tree.state.downcast_mut::<Rippling>();
        state.since.get_or_insert(*now);
        state.now = Some(*now);
        // It turns for as long as it is shown: while the work runs.
        shell.request_redraw();
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        _theme: &iced::Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        use iced::advanced::svg::Renderer as _;
        let state = tree.state.downcast_ref::<Rippling>();
        let turned = match (state.since, state.now) {
            (Some(since), Some(now)) => now.duration_since(since).as_secs_f32() / SPIN_PERIOD,
            _ => 0.0,
        };
        let bounds = layout.bounds();
        renderer.draw_svg(
            iced::advanced::svg::Svg::new(self.handle.clone())
                .rotation(iced::Radians(turned.fract() * std::f32::consts::TAU)),
            bounds,
            bounds.expand(self.size / 4.0),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shown level rises quickly and falls slowly, the same over a
    /// second whatever the frame rate, and arrives exactly.
    #[test]
    fn the_shown_level_eases_the_same_at_any_frame_rate() {
        let run = |fps: u32, heard: f32, from: f32, secs: f32| {
            let dt = 1.0 / fps as f32;
            (0..(secs * fps as f32).round() as usize)
                .fold(from, |shown, _| ease(LEVEL, shown, heard, dt))
        };
        // Rising: most of the way in a tenth of a second.
        let at60 = run(60, 1.0, 0.0, 0.1);
        let at144 = run(144, 1.0, 0.0, 0.1);
        assert!(at60 > 0.85, "{at60}");
        assert!((at60 - at144).abs() < 0.02, "{at60} vs {at144}");
        // Falling: slower.
        let fell = run(60, 0.0, 1.0, 0.1);
        assert!(fell > 0.4, "it sinks, not drops: {fell}");
        // And it gets there.
        assert_eq!(run(60, 0.5, 0.0, 2.0), 0.5);
        assert_eq!(run(60, 0.0, 1.0, 2.0), 0.0);
    }

    /// The ripple is a wave going through the bars: each bar rises and
    /// falls between a third of its height and all of it, as the one
    /// before it did a moment earlier.
    #[test]
    fn a_ripple_travels_through_the_bars() {
        for step in 0..200 {
            let t = step as f32 * 0.013;
            for i in 0..7 {
                let g = ripple_gain(t, i);
                assert!((0.3..=1.0001).contains(&g), "{g}");
                let later = ripple_gain(t + RIPPLE_LAG * RIPPLE_PERIOD, i + 1);
                assert!((g - later).abs() < 1e-3, "bar {i} at {t}: {g} vs {later}");
            }
        }
        // It moves: not the same twice in a row a frame apart.
        assert!((ripple_gain(0.1, 0) - ripple_gain(0.1 + 1.0 / 60.0, 0)).abs() > 1e-3);
    }

    /// Whether the meter asked for another frame after each of `levels`,
    /// one a frame at 60 frames a second.
    fn frames_asked(levels: &[f32]) -> Vec<bool> {
        use iced::window::RedrawRequest;
        use iced_test::runtime::user_interface::{Cache, State, UserInterface};
        let mut renderer = iced_test::futures::futures::executor::block_on(
            <iced::Renderer as iced::advanced::renderer::Headless>::new(
                iced::Font::default(),
                iced::Pixels(16.0),
                None,
            ),
        )
        .expect("a headless renderer");
        let bars = [5.0, 9.0, 13.0];
        let t0 = Instant::now();
        let mut cache = Cache::default();
        let mut asked = Vec::new();
        for (k, &level) in levels.iter().enumerate() {
            let mut ui = UserInterface::build(
                level_meter::<()>(&bars, level),
                Size::new(100.0, 40.0),
                cache,
                &mut renderer,
            );
            let now = t0 + std::time::Duration::from_micros(16_667 * k as u64);
            let (state, _) = ui.update(
                &[Event::Window(iced::window::Event::RedrawRequested(now))],
                mouse::Cursor::Unavailable,
                &mut renderer,
                &mut iced::advanced::clipboard::Null,
                &mut Vec::new(),
            );
            asked.push(matches!(
                state,
                State::Updated {
                    redraw_request: RedrawRequest::NextFrame,
                    ..
                }
            ));
            cache = ui.into_cache();
        }
        asked
    }

    /// The meter asks for frames while its bars move toward a reading, and
    /// none once they are there: a quiet microphone costs nothing.
    #[test]
    fn the_meter_asks_for_frames_only_while_its_bars_move() {
        let asked = frames_asked(&[1.0; 90]);
        assert!(asked[0], "a new reading moves the bars");
        assert!(!asked[89], "at rest, no frames: {asked:?}");
        let moving = asked.iter().take_while(|&&a| a).count();
        assert!(
            moving > 3 && asked[moving..].iter().all(|&a| !a),
            "{asked:?}"
        );
    }

    /// A reading that is no number — a NaN sample from the microphone —
    /// reads as silence: the bars move with the readings after it and come
    /// to rest, rather than staying NaN and asking for every frame after.
    #[test]
    fn a_reading_that_is_no_number_reads_as_silence() {
        let mut levels = vec![0.5; 30];
        levels.extend([f32::NAN; 3]);
        levels.extend([0.8; 90]);
        let asked = frames_asked(&levels);
        assert!(asked[33], "the next reading moves the bars: {asked:?}");
        assert!(!asked[levels.len() - 1], "and they come to rest: {asked:?}");
        assert_eq!(share(f32::NAN), 0.0);
        assert_eq!(share(2.0), 1.0);
    }

    /// No step is ever a jump: each frame moves the shown level a share of
    /// what is left, never all of it at once until it is close.
    #[test]
    fn a_reading_is_eased_toward_not_jumped_to() {
        let first = ease(LEVEL, 0.0, 1.0, 1.0 / 60.0);
        assert!(first > 0.2 && first < 0.4, "{first}");
        let down = ease(LEVEL, 1.0, 0.0, 1.0 / 60.0);
        assert_eq!(
            ease(PROGRESS, 0.8, 0.0, 1.0 / 60.0),
            0.0,
            "a new run starts at nothing"
        );
        assert!(down > 0.85 && down < 0.95, "{down}");
    }
}
