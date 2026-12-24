//! Who made a commit, as a small disc before their name: their picture
//! from the project's host once it has come (`app::faces`), and their
//! initial on a grey disc until then and where there is none. The disc is
//! as large either way, so a picture that comes moves nothing.

use super::*;
use crate::app::faces::Faces;
use iced::widget::{image, row, stack};
use iced::{Border, Color, Theme};

/// The disc's side beside a line of small words.
pub(crate) const FACE: f32 = 16.0;
/// The gap between the disc and the name it stands before.
pub(crate) const FACE_GAP: f32 = 6.0;

/// `author`'s disc, `size` across.
pub(crate) fn face<'a>(faces: &Faces, author: &str, size: f32) -> Element<'a, Message> {
    let round = move |fill: Option<Color>, edge: Color| {
        move |_: &Theme| container::Style {
            background: fill.map(Into::into),
            border: Border {
                radius: (size / 2.0).into(),
                width: if fill.is_some() { 0.0 } else { 1.0 },
                color: edge,
            },
            ..container::Style::default()
        }
    };
    let Some(picture) = faces.picture(author) else {
        // The initial in the disc's middle: a capital fills its line from
        // the baseline up, so its line is as tall as its letters.
        return container(
            text(crate::app::faces::initial(author))
                .size((size * 0.62).round())
                .line_height(1.0)
                .color(theme::fg_muted()),
        )
        .center(size)
        .style(round(Some(theme::wash(0.10)), Color::TRANSPARENT))
        .into();
    };
    // Round as it was read (`app::faces::picture_of`), and a hairline round
    // it: a picture on white had no edge on a light panel.
    stack![
        image(picture.clone())
            .width(size)
            .height(size)
            .content_fit(iced::ContentFit::Cover)
            .filter_method(image::FilterMethod::Linear),
        container(space().width(size).height(size)).style(round(None, theme::wash(0.14))),
    ]
    .into()
}

/// Who made a commit and when, on one line `room` wide: their disc and
/// name at its start, when at its end, whole. The name gives way first,
/// with an ellipsis, and in too little room for a name the disc stands
/// alone.
pub(crate) fn who_when<'a>(
    faces: &Faces,
    author: &str,
    when: String,
    room: f32,
) -> Element<'a, Message> {
    use super::steady::{cut, width_of};
    let who_room = room - FACE - FACE_GAP - width_of(&when, ts::SMALL, crate::fonts::UI) - WHEN_GAP;
    let who = if who_room < WHO_MIN {
        String::new()
    } else {
        cut(author, who_room, ts::SMALL, crate::fonts::UI)
    };
    let said = |s: String| {
        text(s)
            .size(ts::SMALL)
            .color(theme::dim())
            .wrapping(Wrapping::None)
    };
    row![
        face(faces, author, FACE),
        space().width(FACE_GAP),
        said(who),
        space().width(Fill),
        said(when),
    ]
    .align_y(iced::Center)
    .into()
}

/// The least room between who made a commit and when, and the least room a
/// name is said in.
const WHEN_GAP: f32 = 8.0;
const WHO_MIN: f32 = 28.0;
