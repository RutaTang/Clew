//! Text that changes while it is watched — a count, a figure of progress, a
//! timer, a word for what is going on — set in a slot as wide as the widest
//! it will read, so nothing beside it moves as it changes. Figures are of
//! one width already (the vendored shaper's `tnum`); what is left is a
//! figure gaining a digit and a word giving way to a longer one.

use std::cell::RefCell;
use std::collections::HashMap;

use iced::advanced::text as core_text;
use iced::advanced::text::paragraph::Plain;
use iced::widget::{container, text};
use iced::{Element, Font, Size};

thread_local! {
    /// Widths measured, by text, size and font: a status bar redrawn ten
    /// times a second measures the same few strings.
    static MEASURED: RefCell<HashMap<(String, u32, Font), f32>> = RefCell::new(HashMap::new());
}

/// A text cut to fit, by text, size, font and room.
type Fitted = RefCell<HashMap<(String, u32, Font, u32), String>>;

thread_local! {
    /// Texts cut to fit, by text, size, font and room: a list redrawn each
    /// frame cuts the same few paths.
    static ELIDED: Fitted = RefCell::new(HashMap::new());
    /// Texts cut at their end ([`elide_end`]) and in their middle
    /// ([`cut_middle`]), kept the same way. Cut anew at every drawing,
    /// a long list of files — a search's, the Docs list — measured a
    /// trial for every letter it let go, more of them than the widths
    /// kept hold ([`MEASURED_CAP`]): each frame set them all again.
    static ELIDED_END: Fitted = RefCell::new(HashMap::new());
    static CUT_MIDDLE: Fitted = RefCell::new(HashMap::new());
}

/// What `kept` has for `content` at `size` in `font` in `room`, or what
/// `cut` makes of it, kept for the next time.
fn kept_or(
    kept: &'static std::thread::LocalKey<Fitted>,
    content: &str,
    size: f32,
    font: Font,
    room: f32,
    cut: impl FnOnce() -> String,
) -> String {
    let key = (content.to_string(), size.to_bits(), font, room.to_bits());
    if let Some(cut) = kept.with(|m| m.borrow().get(&key).cloned()) {
        return cut;
    }
    let cut = cut();
    kept.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() >= MEASURED_CAP {
            m.clear();
        }
        m.insert(key, cut.clone());
    });
    cut
}

/// `content` cut from its start to fit `room` wide at `size` in `font`: an
/// ellipsis, then as much of its end as fits — from a `/` where one does, so
/// a path keeps its last folders whole. Whole when it fits; a bare ellipsis
/// when nothing of it does.
pub(crate) fn elide_start(content: &str, size: f32, font: Font, room: f32) -> String {
    if width_of(content, size, font) <= room {
        return content.to_string();
    }
    let key = (content.to_string(), size.to_bits(), font, room.to_bits());
    if let Some(cut) = ELIDED.with(|m| m.borrow().get(&key).cloned()) {
        return cut;
    }
    let fits = |at: usize| {
        let cut = format!("…{}", &content[at..]);
        (width_of(&cut, size, font) <= room).then_some(cut)
    };
    let at_separator = content
        .char_indices()
        .filter(|&(_, c)| c == '/')
        .find_map(|(i, _)| fits(i));
    let cut = at_separator
        .or_else(|| content.char_indices().skip(1).find_map(|(i, _)| fits(i)))
        .unwrap_or_else(|| "…".to_string());
    ELIDED.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() >= MEASURED_CAP {
            m.clear();
        }
        m.insert(key, cut.clone());
    });
    cut
}

/// `content` cut at its end to fit `room` wide at `size` in `font`: as much
/// of its start as fits, then an ellipsis. Whole when it fits.
pub(crate) fn elide_end(content: &str, size: f32, font: Font, room: f32) -> String {
    if width_of(content, size, font) <= room {
        return content.to_string();
    }
    kept_or(&ELIDED_END, content, size, font, room, || {
        let mut cut: Vec<usize> = content.char_indices().map(|(i, _)| i).collect();
        cut.reverse();
        cut.into_iter()
            .map(|at| format!("{}…", content[..at].trim_end()))
            .find(|s| width_of(s, size, font) <= room)
            .unwrap_or_else(|| "…".to_string())
    })
}

/// How many widths [`width_of`] keeps before it forgets them all: more
/// than a search's results (2,000), each measured to be cut — at 512 the
/// cache was wiped several times over within one frame.
const MEASURED_CAP: usize = 8192;

thread_local! {
    /// Texts [`cut`] to fit, by text, size, font and room: a list of
    /// results redrawn each frame cut each of its rows again, a search of
    /// the measuring each.
    static CUT: RefCell<HashMap<(String, u32, Font, u32), String>> = RefCell::new(HashMap::new());
}

/// The interface face's ascent and descent, per point of size (Inter's
/// 2728 and 680 of 2816 to the em).
const ASCENT: f32 = 0.96875;
const DESCENT: f32 = 0.24148;
/// A line's height over its text's size, where a text sets none (iced's).
const LINE_HEIGHT: f32 = 1.3;

/// How far under its line's top a text of `size` has its baseline, as the
/// shaper sets it (`vendor/cosmic-text`, as a browser does): the face's
/// ascent and descent each rounded to a whole pixel, the leading over them
/// floored to one.
pub(crate) fn baseline_under_top(size: f32) -> f32 {
    let (ascent, descent) = ((ASCENT * size).round(), (DESCENT * size).round());
    ((LINE_HEIGHT * size - (ascent + descent)) / 2.0).floor() + ascent
}

/// How far words of size `small` come down to stand on the baseline of the
/// words of size `large` beside them, in a row that sets both on its
/// middle: there, small words ride high beside large ones — a run's
/// "running" stood a pixel over the baseline of its "Run", and read as out
/// of line with it. What the larger's baseline is under the smaller's,
/// each from its line's top, less what the smaller line's top is already
/// under the larger's. Worked out from the face alone (half of what its
/// ascent has over its descent, per point of the difference), it was half
/// a pixel short of where the shaper sets them.
pub(crate) fn baseline_drop(large: f32, small: f32) -> f32 {
    let centred = LINE_HEIGHT * (large - small) / 2.0;
    baseline_under_top(large) - baseline_under_top(small) - centred
}

/// `content`, words of size `small`, set on the baseline of the words of
/// size `large` beside them in a row that centres what it holds
/// ([`baseline_drop`]). A row centres what it holds, so twice the drop
/// over them moves them down by it — or under them, up.
pub(crate) fn on_baseline<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    large: f32,
    small: f32,
) -> Element<'a, Message> {
    let drop = baseline_drop(large, small);
    container(content)
        .padding(iced::Padding {
            top: (2.0 * drop).max(0.0),
            bottom: (-2.0 * drop).max(0.0),
            ..iced::Padding::ZERO
        })
        .into()
}

/// The width `content` is set in at `size` in `font`, on one line, to the
/// whole pixel above.
pub(crate) fn width_of(content: &str, size: f32, font: Font) -> f32 {
    let key = (content.to_string(), size.to_bits(), font);
    if let Some(width) = MEASURED.with(|m| m.borrow().get(&key).copied()) {
        return width;
    }
    let paragraph = Plain::<iced::advanced::graphics::text::Paragraph>::new(core_text::Text {
        content: content.to_string(),
        bounds: Size::INFINITE,
        size: size.into(),
        line_height: core_text::LineHeight::default(),
        font,
        align_x: core_text::Alignment::Left,
        align_y: iced::alignment::Vertical::Top,
        shaping: core_text::Shaping::Advanced,
        wrapping: core_text::Wrapping::None,
    });
    let width = paragraph.min_bounds().width.ceil();
    #[cfg(test)]
    SET.with(|set| set.set(set.get() + 1));
    MEASURED.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() >= MEASURED_CAP {
            m.clear();
        }
        m.insert(key, width);
    });
    width
}

#[cfg(test)]
thread_local! {
    /// How many texts [`width_of`] has set to measure them, on this
    /// thread.
    static SET: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The widest of `contents` at `size` in `font`.
pub(crate) fn widest(contents: &[&str], size: f32, font: Font) -> f32 {
    contents
        .iter()
        .map(|c| width_of(c, size, font))
        .fold(0.0, f32::max)
}

/// `shown`, set at `size` in the interface's font, in a slot as wide as the
/// widest of `widest_of` — what it will read at its widest (a count at its
/// total, the longest of the words it switches between) — and never
/// narrower than itself.
pub(crate) fn slot<'a, Message: 'a>(
    shown: text::Text<'a>,
    shown_content: &str,
    widest_of: &[&str],
    size: f32,
) -> Element<'a, Message> {
    let font = crate::fonts::UI;
    let width = widest(widest_of, size, font).max(width_of(shown_content, size, font));
    container(shown.wrapping(text::Wrapping::None))
        .width(width)
        .into()
}

/// `content` as it fits in `room` at `size` in the UI font: whole, or with
/// its middle let go for an ellipsis — for a path, whose start says where
/// it is and whose end which one it is (cut at its end, two folders under
/// one long place read the same).
pub(crate) fn cut_middle(content: &str, room: f32, size: f32) -> String {
    let font = crate::fonts::UI;
    if width_of(content, size, font) <= room {
        return content.to_string();
    }
    kept_or(&CUT_MIDDLE, content, size, font, room, || {
        let chars: Vec<char> = content.chars().collect();
        let with = |n: usize| {
            let head = n.div_ceil(2);
            let tail = n / 2;
            let mut cut: String = chars[..head].iter().collect();
            cut.push('…');
            cut.extend(&chars[chars.len() - tail..]);
            cut
        };
        // The most characters that, with the ellipsis, still fit.
        let (mut lo, mut hi) = (0usize, chars.len().saturating_sub(1));
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if width_of(&with(mid), size, font) <= room {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        with(lo)
    })
}

/// `content` as it fits in `room` at `size` in `font`: whole, or cut short
/// with an ellipsis where it would run past.
pub(crate) fn cut(content: &str, room: f32, size: f32, font: Font) -> String {
    let key = (content.to_string(), size.to_bits(), font, room.to_bits());
    if let Some(cut) = CUT.with(|m| m.borrow().get(&key).cloned()) {
        return cut;
    }
    let cut = cut_measured(content, room, size, font);
    CUT.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() >= MEASURED_CAP {
            m.clear();
        }
        m.insert(key, cut.clone());
    });
    cut
}

/// A text cut to lines, by text, room, lines, size and font: the key of
/// [`CUT_LINES`].
type CutKey = (String, u32, usize, u32, Font);

thread_local! {
    /// Texts cut to a number of lines, by what they were cut for.
    static CUT_LINES: RefCell<HashMap<CutKey, String>> = RefCell::new(HashMap::new());
}

/// `content` as it fits in `lines` lines `room` wide at `size` in `font`,
/// its lines `line_height` apart: whole, or cut after its last whole word
/// that leaves room for an ellipsis. A note's summary clipped at its box's
/// foot ended mid-sentence, the line under it sliced through.
pub(crate) fn cut_lines(
    content: &str,
    room: f32,
    lines: usize,
    size: f32,
    line_height: f32,
    font: Font,
) -> String {
    let key = (
        content.to_string(),
        room.to_bits(),
        lines,
        size.to_bits(),
        font,
    );
    if let Some(cut) = CUT_LINES.with(|m| m.borrow().get(&key).cloned()) {
        return cut;
    }
    let tall = |s: &str| {
        let paragraph =
            Plain::<<iced::Renderer as core_text::Renderer>::Paragraph>::new(core_text::Text {
                content: s.to_string(),
                bounds: Size::new(room.max(1.0), f32::INFINITY),
                size: size.into(),
                line_height: text::LineHeight::Relative(line_height),
                font,
                align_x: core_text::Alignment::Left,
                align_y: iced::alignment::Vertical::Top,
                shaping: core_text::Shaping::default(),
                wrapping: core_text::Wrapping::WordOrGlyph,
            });
        paragraph.min_bounds().height
    };
    // Half a line of slack: a box of `lines` lines, not one more.
    let most = (lines as f32 + 0.5) * size * line_height;
    let cut = if lines == 0 {
        String::new()
    } else if tall(content) <= most {
        content.to_string()
    } else {
        // Cut only between words.
        let ends: Vec<usize> = content
            .char_indices()
            .filter(|&(_, c)| c.is_whitespace())
            .map(|(i, _)| i)
            .collect();
        // A sentence that ends there ends in the ellipsis: not in four dots.
        let with = |n: usize| {
            let kept = content[..ends[n]].trim_end();
            format!("{}…", kept.trim_end_matches(['.', ',', ';', ':', '…']))
        };
        let (mut lo, mut hi) = (0usize, ends.len());
        // The most words that, with the ellipsis, still fit.
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if tall(&with(mid - 1)) <= most {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        if lo == 0 {
            "…".to_string()
        } else {
            with(lo - 1)
        }
    };
    CUT_LINES.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() >= MEASURED_CAP {
            m.clear();
        }
        m.insert(key, cut.clone());
    });
    cut
}

/// [`cut`], measured.
fn cut_measured(content: &str, room: f32, size: f32, font: Font) -> String {
    if width_of(content, size, font) <= room {
        return content.to_string();
    }
    let chars: Vec<char> = content.chars().collect();
    let with = |n: usize| {
        let mut cut: String = chars[..n].iter().collect::<String>().trim_end().to_string();
        cut.push('…');
        cut
    };
    // The most characters that, with the ellipsis, still fit.
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if width_of(&with(mid), size, font) <= room {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    with(lo)
}

/// `n` with all its digits made the widest a figure is: what a count reads
/// at its widest once it has `n`'s digits. With figures of one width every
/// digit is as wide as `0`.
pub(crate) fn widest_figure(n: &str) -> String {
    n.chars()
        .map(|c| if c.is_ascii_digit() { '0' } else { c })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Figures are of one width: a count reads as wide whatever its digits,
    /// and only a digit more widens it.
    #[test]
    fn figures_are_of_one_width() {
        let ui = crate::fonts::UI;
        crate::fonts::load();
        let one = width_of("Explaining 111/5289", 12.0, ui);
        let eight = width_of("Explaining 888/5289", 12.0, ui);
        assert!((one - eight).abs() < 0.5, "{one} vs {eight}");
        let more = width_of("Explaining 1111/5289", 12.0, ui);
        assert!(more > one, "{more} vs {one}");
    }

    /// A slot's width is what its widest reading would take.
    #[test]
    fn the_widest_is_the_widest() {
        let ui = crate::fonts::UI;
        crate::fonts::load();
        let short = width_of("Ready", 12.0, ui);
        let long = width_of("Starting…", 12.0, ui);
        assert_eq!(widest(&["Ready", "Starting…"], 12.0, ui), short.max(long));
        assert_eq!(widest_figure("1,234/5,289"), "0,000/0,000");
    }

    /// What does not fit is cut short with an ellipsis, and fits; what
    /// fits is left whole.
    #[test]
    fn what_does_not_fit_is_cut_short() {
        let ui = crate::fonts::UI;
        crate::fonts::load();
        let long = "rust-analyzer cargo check: hyper_rustls (lib)";
        let room = width_of("rust-analyzer cargo", 12.0, ui);
        let cut_short = cut(long, room, 12.0, ui);
        assert!(cut_short.ends_with('…'), "{cut_short}");
        assert!(width_of(&cut_short, 12.0, ui) <= room, "{cut_short}");
        assert!(long.starts_with(cut_short.trim_end_matches('…')));
        assert_eq!(cut("ready", room, 12.0, ui), "ready");
    }

    /// A name cut at its end and a folder cut in its middle are cut
    /// once: asked for again — the next frame's drawing of the same row
    /// — nothing is measured but the whole text, even with every width
    /// forgotten in between, as a long list makes them be.
    #[test]
    fn a_text_cut_to_fit_is_cut_once() {
        let ui = crate::fonts::UI;
        crate::fonts::load();
        let name = "a_rather_long_file_name_that_does_not_fit_its_row.rs";
        let folder = "crates/somewhere/deep/inside/the/project/and/deeper/still";
        let room = width_of("a_rather_long_file", 13.0, ui);
        let set_by = |cut: &dyn Fn() -> String| {
            MEASURED.with(|m| m.borrow_mut().clear());
            let before = SET.with(|set| set.get());
            let cut = cut();
            (cut, SET.with(|set| set.get()) - before)
        };
        let at_end = || elide_end(name, 13.0, ui, room);
        let (first, _) = set_by(&at_end);
        assert!(first.ends_with('…') && width_of(&first, 13.0, ui) <= room);
        assert!(name.starts_with(first.trim_end_matches('…')), "{first}");
        let (again, set) = set_by(&at_end);
        assert_eq!((again, set), (first, 1), "cut at its end again");

        let in_middle = || cut_middle(folder, room, 11.0);
        let (first, _) = set_by(&in_middle);
        assert!(first.contains('…') && width_of(&first, 11.0, ui) <= room);
        assert!(first.starts_with("crates/") && first.ends_with("still"));
        let (again, set) = set_by(&in_middle);
        assert_eq!((again, set), (first, 1), "cut in its middle again");
    }
}
