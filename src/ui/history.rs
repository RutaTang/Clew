//! The History view (`app::history`): the project's commits as an IDE's
//! git log shows them — each beside the lane it runs in, the names that
//! point at it, who made it and when — opened to its message and the files
//! it changed, each read at that commit in Time Travel; the uncommitted
//! changes above them; under a search of them — by message, author, commit
//! id or a file they touched — and the switch between this branch and
//! every one.

use super::*;
use crate::app::history::{GraphRow, HistoryView};
use clew_protocol::{CommitDetail, LogCommit, LogRef, RefKind};
use iced::widget::{column, row};

/// A commit's row: its subject over who and when.
pub(crate) const ROW_H: f32 = 44.0;
/// A commit row's two lines — its subject (with the names on it), what
/// commit it is under that — and the room between them: set heights, for
/// its dot to be drawn on the subject's line.
const SUBJECT_LINE_H: f32 = 18.0;
const META_LINE_H: f32 = 15.0;
const LINES_GAP: f32 = 3.0;
/// Where a commit's dot sits down its row: on its subject's line, the two
/// lines centred in the row. In the row's middle, it stood between the
/// subject and the line under it, beside neither.
pub(crate) const DOT_Y: f32 =
    (ROW_H - (SUBJECT_LINE_H + LINES_GAP + META_LINE_H)) / 2.0 + SUBJECT_LINE_H / 2.0;
/// The space a lane takes, and the most lanes drawn (more run on unseen).
const LANE_W: f32 = 12.0;
const MAX_LANES: usize = 8;
/// The lanes' space before the first.
const LANE_PAD: f32 = 6.0;
/// The lanes' width with one lane: before any commit is drawn.
const ONE_LANE_W: f32 = LANE_PAD * 2.0 + LANE_W;
/// The uncommitted row's clock.
const CLOCK: f32 = 13.0;

/// The History view.
pub(crate) fn history_tab(app: &App) -> Element<'_, Message> {
    let h = &app.proj.git_log;
    if app.proj.project.is_none() {
        return empty_state(Glyph::Branch, tr!("No Project Open"), "", None);
    }
    // The rows a voice counts down: "open the second".
    super::heard::list();
    let header = header(h);
    let body: Element<'_, Message> = if h.commits.is_empty() {
        let (mark, title, said): (Glyph, &str, String) = match &h.error {
            Some(_) if h.no_repository() => {
                (Glyph::Branch, tr!("Not a Git Repository"), String::new())
            }
            // Under a title, only why something failed: git's own words.
            Some(e) => (Glyph::Branch, tr!("Could Not Read the History"), e.clone()),
            None if h.loading || !h.asked => {
                (Glyph::Branch, tr!("Reading the History…"), String::new())
            }
            // What every search says when it finds nothing.
            None if !h.query.trim().is_empty() => (Glyph::Search, tr!("No Matches"), String::new()),
            None => (Glyph::Branch, tr!("No Commits"), String::new()),
        };
        // A commit the search names by its id, found: that is the match —
        // "No Matches" under it contradicted it.
        let found_by_id = matches!(&h.by_id, Some((_, Ok(Some(_)))));
        // The empty state every view has, as "No project open" above: a
        // grey title and line in the corner read as a second style.
        let note: Element<'_, Message> = if found_by_id && h.error.is_none() {
            space().height(0).into()
        } else if h.error.is_none() && (h.loading || !h.asked) {
            // Being read: said once the wait has lasted.
            super::sidebar::loading_state(mark, title)
        } else {
            empty_state(mark, title, &said, None)
        };
        column![
            changes_rows(app, h, ONE_LANE_W),
            by_id_row(app, h, ONE_LANE_W),
            note
        ]
        .padding([0.0, super::sidebar::SIDE_PAD])
        .into()
    } else {
        commit_list(app, h)
    };
    column![header, body].height(Fill).into()
}

/// The view's head, as the Notes view's is: its search, and under it the
/// switch between this branch and every one. Nothing else: the file a
/// search is about is in the search (a chip under the switch said it a
/// second time, with a × of its own), and the view reads itself again when
/// its repository moves (a Refresh stood beside the field).
fn header<'a>(h: &'a HistoryView) -> Element<'a, Message> {
    let field = super::sidebar::search_box(
        tr!("Search Commits"),
        &h.query,
        Some(super::history_search_id()),
        |q| Message::History(HistoryMsg::Query(q)),
        None,
        Message::History(HistoryMsg::Query(String::new())),
        None,
    );
    let sides = [
        (tr!("This Branch").to_string(), false),
        (tr!("All Branches").to_string(), true),
    ];
    let scope = if h.one_side() {
        // Every commit there is, is on this branch (or there is no
        // repository, no commit): the switch has nothing to switch to. In
        // its place, faded, as any control that can do nothing now —
        // pressed, it moved and the list stayed as it was.
        super::form::segmented_across_off(sides.map(|(label, all)| (label, all == h.all)))
    } else {
        super::form::segmented_across(sides.map(|(label, all)| {
            (
                label,
                all == h.all,
                Message::History(HistoryMsg::AllBranches(all)),
            )
        }))
    };
    container(column![field, scope].spacing(HEAD_GAP))
        .padding(Padding {
            top: 0.0,
            right: super::sidebar::SIDE_PAD,
            bottom: HEAD_FOOT,
            left: super::sidebar::SIDE_PAD,
        })
        .into()
}

/// The gap between the search and the switch under it, and the room under
/// the head before the list: the Notes view's (`sidebar::record_head`).
const HEAD_GAP: f32 = 6.0;
const HEAD_FOOT: f32 = 12.0;

/// The commits, a lane graph beside them, an opened one's detail under it,
/// and the next page as the list nears its end.
fn commit_list<'a>(app: &'a App, h: &'a HistoryView) -> Element<'a, Message> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let lanes = h
        .graph
        .iter()
        .map(GraphRow::width)
        .max()
        .unwrap_or(1)
        .clamp(1, MAX_LANES);
    let lanes_w = LANE_PAD * 2.0 + lanes as f32 * LANE_W;
    // What a row has for its words, right of its lanes: cut to it with an
    // ellipsis, not clipped mid-letter.
    let room = (list_w(app) - lanes_w - ROW_PAD_R - 2.0).max(0.0);
    let mut rows: Vec<Element<'a, Message>> =
        vec![changes_rows(app, h, lanes_w), by_id_row(app, h, lanes_w)];
    for (c, g) in h.commits.iter().zip(&h.graph) {
        let open = h.open.as_deref() == Some(c.sha.as_str());
        rows.push(commit_row(c, g, lanes_w, room, open, now));
        // Opened once it has been read: it opened on a line saying so
        // and then a moment later on the whole detail, everything below
        // moving twice. (A commit is read in well under a second.)
        if open && h.details.contains_key(c.sha.as_str()) {
            rows.push(
                row![
                    canvas_of(g, false, lanes_w, Length::Fill),
                    container(commit_detail(h, &c.sha, room, now))
                        .padding(Padding {
                            top: 2.0,
                            right: ROW_PAD_R,
                            bottom: 10.0,
                            left: 0.0,
                        })
                        .width(Fill),
                ]
                .into(),
            );
        }
    }
    let more = || {
        button(text(tr!("More Commits")).size(ts::SMALL))
            .style(theme::toolbar_button)
            .padding([3, 10])
            .on_press(super::heard::said(
                tr!("More Commits"),
                Message::History(HistoryMsg::More),
            ))
    };
    let foot: Element<'a, Message> = if h.loading {
        // Where More commits stands, and as tall as it.
        super::meter::working_line((ts::SMALL * 1.3).ceil() + 6.0)
    } else if let Some(e) = &h.error {
        // Why the next page did not come — it was under "More Commits",
        // and scrolling read no further — and the button to ask again.
        let said = text(e.clone())
            .size(ts::SMALL)
            .color(theme::danger())
            .wrapping(Wrapping::WordOrGlyph);
        if h.more {
            column![said, more()].spacing(6).into()
        } else {
            said.into()
        }
    } else if h.more {
        more().into()
    } else {
        space().height(0).into()
    };
    rows.push(container(foot).padding([8, 12]).into());
    // Its rows' bands at the sidebar's line for boxes, as the views' switch
    // above them: the graph's rail began at the panel's edge, its clock
    // standing out left of everything over it.
    scrollable(
        Column::with_children(rows)
            .width(Fill)
            .padding([0.0, super::sidebar::SIDE_PAD]),
    )
    .direction(thin_scroll())
    .style(theme::overlay_scrollbar)
    .on_scroll(|viewport| {
        Message::History(HistoryMsg::Scrolled {
            near_end: viewport.relative_offset().y > 0.9,
        })
    })
    .height(Fill)
    .into()
}

/// One commit's row: its lane, its names, its subject; under them who made
/// it and, at the row's end, when.
fn commit_row<'a>(
    c: &LogCommit,
    g: &GraphRow,
    lanes_w: f32,
    room: f32,
    open: bool,
    now: i64,
) -> Element<'a, Message> {
    use super::steady::{cut, width_of};
    let mut first = row![].spacing(GAP).align_y(iced::Center);
    // The names on it, while they leave the subject most of the row; the
    // rest counted in one more ("+2"), which names them when pointed at.
    let (names, counted, left) = badges_in(c, room);
    let shown = names.len();
    for (r, name) in c.refs.iter().zip(names) {
        first = first.push(ref_badge(r.kind, name));
    }
    if counted {
        let rest: Vec<&str> = c.refs[shown..].iter().map(|r| r.name.as_str()).collect();
        first = first.push(super::toolbar::tip_wrapped(
            container(
                text(format!("+{}", rest.len()))
                    .size(ts::CAPTION)
                    .color(theme::dim()),
            )
            .padding(theme::chip_pad(5.0))
            .style(theme::chip),
            rest.join(", "),
            iced::widget::tooltip::Position::Bottom,
        ));
    }
    first = first.push(
        text(cut(&c.subject, left.max(0.0), ts::BODY, crate::fonts::UI))
            .size(ts::BODY)
            .color(theme::fg())
            .wrapping(Wrapping::None),
    );
    // Who, and when at the row's end, whole: said as one line ("27ae650 by
    // Amrit Krishnan, 1 year ago") the sidebar cut it at "1…", and no row
    // said when. The name gives way first. (Its id is in the commit opened,
    // beside what copies it.)
    let when = crate::i18n::ago(c.time, now);
    let who_room = room - width_of(&when, ts::SMALL, crate::fonts::UI) - META_GAP;
    let who = if who_room < WHO_MIN {
        String::new()
    } else {
        cut(&c.author, who_room, ts::SMALL, crate::fonts::UI)
    };
    let meta = |s: String| {
        text(s)
            .size(ts::SMALL)
            .color(theme::dim())
            .wrapping(Wrapping::None)
    };
    let words = column![
        container(first)
            .clip(true)
            .width(Fill)
            .height(SUBJECT_LINE_H)
            .align_y(iced::Center),
        container(row![meta(who), space().width(Fill), meta(when)].align_y(iced::Center))
            .clip(true)
            .width(Fill)
            .height(META_LINE_H)
            .align_y(iced::Center),
    ]
    .spacing(LINES_GAP);
    let subject = c.subject.clone();
    let msg = super::heard::row(
        move || subject,
        Message::History(HistoryMsg::Toggle(c.sha.clone())),
    );
    button(
        row![
            canvas_of(g, true, lanes_w, Length::Fixed(ROW_H)),
            container(words)
                .padding(Padding {
                    top: 0.0,
                    right: ROW_PAD_R,
                    bottom: 0.0,
                    left: 0.0,
                })
                .center_y(ROW_H)
                .width(Fill),
        ]
        .height(ROW_H),
    )
    .style(theme::list_row(open))
    .padding(0)
    .width(Fill)
    .on_press(msg)
    .into()
}

/// The gap between a row's badges and its subject.
const GAP: f32 = 4.0;
/// The least room between who made a commit and when, and the least room a
/// name is said in: in less, the row says when alone.
const META_GAP: f32 = 8.0;
const WHO_MIN: f32 = 28.0;

/// The least room a row keeps its subject: its names give way to it — the
/// count of the rest first, then the first name's own letters. In a
/// sidebar at its narrowest a branch's name and its "+1" were the whole
/// line, the commit under them nameless.
const SUBJECT_MIN: f32 = 40.0;
/// The least room a name is said in: in less, the row says no name.
const NAME_MIN: f32 = 18.0;

/// The names a commit's row shows as badges, each as it is written there —
/// while they leave the subject most of the row — whether the rest are
/// counted in one more ("+2"), and the room left the subject.
fn badges_in(c: &LogCommit, room: f32) -> (Vec<String>, bool, f32) {
    use super::steady::{cut, width_of};
    let mut names = Vec::new();
    let mut left = room;
    for (i, r) in c.refs.iter().enumerate() {
        // The first is on the row whatever the others take, in the room
        // the subject's least leaves it.
        let most = if i == 0 {
            (room - SUBJECT_MIN - GAP - badge_width(r.kind, "")).min(BADGE_NAME_MAX)
        } else {
            BADGE_NAME_MAX
        };
        if most < NAME_MIN {
            break;
        }
        let name = cut(&r.name, most, ts::CAPTION, crate::fonts::UI);
        let w = badge_width(r.kind, &name) + GAP;
        if i > 0 && room - (left - w) > room * 0.5 {
            break;
        }
        left -= w;
        names.push(name);
    }
    let rest = c.refs.len() - names.len();
    let count_w = width_of(&format!("+{rest}"), ts::CAPTION, crate::fonts::UI) + 10.0 + GAP;
    let counted = rest > 0 && !names.is_empty() && left - count_w >= SUBJECT_MIN;
    if counted {
        left -= count_w;
    }
    (names, counted, left)
}

/// The names a commit's row does not say whole — counted in its "+2", cut,
/// or left off a narrow row — all of them, for the commit opened to say;
/// none where the row says each.
fn names_cut(c: &LogCommit, room: f32) -> &[LogRef] {
    let (names, _, _) = badges_in(c, room);
    let whole = names.len() == c.refs.len() && c.refs.iter().zip(&names).all(|(r, n)| r.name == *n);
    if whole { &[] } else { &c.refs }
}

/// Whether `subject` reads whole in `room`: an opened commit says it again
/// only where its row had to cut it.
fn subject_cut(subject: &str, room: f32) -> bool {
    super::steady::cut(subject, room.max(0.0), ts::BODY, crate::fonts::UI) != subject
}

/// A name pointing at a commit: the branch checked out in the accent, other
/// branches plain, remote ones and tags quieter.
fn ref_badge(kind: RefKind, name: String) -> Element<'static, Message> {
    let (color, mark) = match kind {
        RefKind::Head => (theme::accent(), None),
        RefKind::Branch => (theme::fg_muted(), None),
        RefKind::Remote => (theme::dim(), None),
        RefKind::Tag => (theme::warning(), Some(Glyph::Tag)),
    };
    let mut line = row![].spacing(3).align_y(iced::Center);
    if let Some(g) = mark {
        line = line.push(glyph::icon(g, color, 10.0));
    }
    line = line.push(
        text(name)
            .size(ts::CAPTION)
            .color(color)
            .wrapping(Wrapping::None),
    );
    container(line)
        .padding(theme::chip_pad(5.0))
        .style(theme::chip)
        .into()
}

/// How wide [`ref_badge`] draws `name`: its padding, a tag's mark.
fn badge_width(kind: RefKind, name: &str) -> f32 {
    let mark = if kind == RefKind::Tag {
        10.0 + 3.0
    } else {
        0.0
    };
    super::steady::width_of(name, ts::CAPTION, crate::fonts::UI) + 10.0 + mark
}

/// How wide the list's rows are: the sidebar less its room each side.
fn list_w(app: &App) -> f32 {
    app.sidebar_width - 2.0 * super::sidebar::SIDE_PAD
}

/// Widest a branch or tag's name reads on a commit's row before it is cut.
const BADGE_NAME_MAX: f32 = 110.0;
/// Room right of a commit's words, to its band's edge: they end where the
/// sidebar's words do, its controls' and counts'.
const ROW_PAD_R: f32 = super::sidebar::SIDE_TEXT_X - super::sidebar::SIDE_PAD;

/// An opened commit: its message's body, its parents, the files it
/// changed — each read at this commit in Time Travel.
fn commit_detail<'a>(
    h: &'a HistoryView,
    sha: &'a str,
    room: f32,
    now: i64,
) -> Element<'a, Message> {
    let note = |s: String| -> Element<'a, Message> {
        text(s)
            .size(ts::SMALL)
            .color(theme::dim())
            .wrapping(Wrapping::WordOrGlyph)
            .into()
    };
    let d = match h.details.get(sha) {
        // Read in a moment, mostly: the mark once the wait has lasted.
        None => return super::late::working(sha),
        Some(Err(e)) => return note(e.clone()),
        Some(Ok(None)) => return note(tr!("This commit is not in the repository.").into()),
        Some(Ok(Some(d))) => d,
    };
    let row = h.commits.iter().find(|c| c.sha == sha);
    let cut_in_row = row.is_none_or(|c| subject_cut(&c.subject, badges_in(c, room).2));
    let names = row.map_or(&[][..], |c| names_cut(c, room));
    detail_of(d, room, now, cut_in_row, names)
}

fn detail_of<'a>(
    d: &'a CommitDetail,
    room: f32,
    now: i64,
    cut_in_row: bool,
    names: &[LogRef],
) -> Element<'a, Message> {
    let mut col = column![].spacing(6);
    // The names on it, each whole, where its row counted some in a "+2" or
    // cut one short: they were said nowhere.
    if !names.is_empty() {
        col = col.push(
            Row::with_children(names.iter().map(|r| ref_badge(r.kind, r.name.clone())))
                .spacing(GAP)
                .wrap()
                .vertical_spacing(GAP),
        );
    }
    // The whole message: its subject where the row cut it to one line — an
    // opened commit never said it whole, and where the row says it whole,
    // saying it again under it read as a stutter — and its body, its
    // paragraphs joined again where git broke them at 72 columns.
    let (subject, body) = d
        .message
        .split_once('\n')
        .map_or((d.message.as_str(), ""), |(s, rest)| (s, rest.trim()));
    if cut_in_row {
        col = col.push(
            text(subject.trim().to_string())
                .size(ts::BODY)
                .color(theme::fg())
                .wrapping(Wrapping::WordOrGlyph),
        );
    }
    if !body.is_empty() {
        col = col.push(
            text(reflow(body))
                .size(ts::SMALL)
                .color(theme::fg_muted())
                .wrapping(Wrapping::WordOrGlyph),
        );
    }
    // Its id, with what copies it whole beside it, and its day at the
    // line's end, under the row's "1 year ago"; what it merged on a line
    // of its own. As one sentence beside a "Copy ID" button it broke over
    // two lines, and the id it copied was said in the row above.
    let copy = tr!("Copy ID");
    col = col.push(
        row![
            text(short_sha(&d.sha))
                .size(ts::SMALL)
                .font(crate::fonts::CODE)
                .color(theme::fg_muted())
                .wrapping(Wrapping::None),
            super::chrome::row_action(
                Glyph::Copy,
                copy,
                Some(Message::History(HistoryMsg::CopyId(d.sha.clone()))),
            ),
            space().width(Fill),
            text(super::panes::short_date(d.time, now))
                .size(ts::SMALL)
                .color(theme::dim())
                .wrapping(Wrapping::None),
        ]
        .spacing(2)
        .align_y(iced::Center),
    );
    if d.parents.len() > 1 {
        let parents: Vec<String> = d.parents.iter().map(|p| short_sha(p)).collect();
        col = col.push(
            text(tr!("Merge of {parents}", parents = parents.join(", ")))
                .size(ts::SMALL)
                .color(theme::dim())
                .wrapping(Wrapping::WordOrGlyph),
        );
    }
    // The files it changed, with no count over them ("3 files changed"
    // headed what the rows under it already show); what a long list leaves
    // out is said where it stops.
    let mut files = Column::new().spacing(0);
    for f in &d.files {
        files = files.push(file_row(&d.sha, f, room));
    }
    if d.more_files > 0 {
        files = files.push(
            container(
                text(trn!("… and 1 more", "… and {n} more", d.more_files))
                    .size(ts::SMALL)
                    .color(theme::dim()),
            )
            // Under the files' names: past a row's padding, its status
            // letter and the gap after it.
            .padding(Padding {
                top: 3.0,
                right: 4.0,
                bottom: 3.0,
                left: 4.0 + 12.0 + 4.0,
            }),
        );
    }
    col.push(files).into()
}

/// A commit message's body as prose: the lines of each paragraph joined
/// (git wraps them at 72 columns, and the panel wraps them again), a list's
/// items and indented lines kept as written.
fn reflow(body: &str) -> String {
    body.split("\n\n")
        .map(|paragraph| {
            let lines: Vec<&str> = paragraph.lines().collect();
            // Trailers ("Signed-off-by: …", "Co-Authored-By: …") are a line
            // each: they were joined into one.
            let trailer = |line: &&str| {
                line.split_once(": ").is_some_and(|(key, _)| {
                    key.starts_with(|c: char| c.is_ascii_alphabetic())
                        && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                })
            };
            let kept = lines.iter().all(trailer)
                || lines.iter().any(|line| {
                    let t = line.trim_start();
                    line.starts_with([' ', '\t'])
                        || t.starts_with(['-', '*', '+', '>', '|'])
                        || t.split_once(['.', ')']).is_some_and(|(n, _)| {
                            !n.is_empty() && n.len() <= 3 && n.bytes().all(|b| b.is_ascii_digit())
                        })
                });
            if kept {
                paragraph.to_string()
            } else {
                lines.iter().map(|l| l.trim()).collect::<Vec<_>>().join(" ")
            }
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// A file a commit changed: its status, its path (folder quieter), the
/// lines it gained and lost. Pressed, it is read as the commit left it.
fn file_row<'a>(sha: &str, f: &'a clew_protocol::CommitFile, room: f32) -> Element<'a, Message> {
    use super::steady::{cut, width_of};
    let (letter_color, deleted) = match f.status {
        'A' => (theme::success(), false),
        'D' => (theme::danger(), true),
        'R' | 'C' => (theme::info(), false),
        _ => (theme::accent(), false),
    };
    let stats: Vec<(String, iced::Color)> = match (f.added, f.removed) {
        (Some(a), Some(r)) => vec![
            (format!("+{a}"), theme::success()),
            (format!("\u{2212}{r}"), theme::danger()),
        ],
        _ => vec![(tr!("binary").to_string(), theme::dim())],
    };
    // The name, then its folder, in what the letter and the counts leave:
    // each cut with an ellipsis, the name first to keep.
    let stats_w: f32 = stats
        .iter()
        .map(|(s, _)| width_of(s, ts::CAPTION, crate::fonts::CODE) + 4.0)
        .sum();
    let names_room = (room - 8.0 - 12.0 - 4.0 - stats_w).max(0.0);
    let (dir, name) = match f.rel.rsplit_once('/') {
        Some((dir, name)) => (format!("{dir}/"), name.to_string()),
        None => (String::new(), f.rel.clone()),
    };
    let name = cut(&name, names_room, ts::SMALL, crate::fonts::UI);
    let dir_room = names_room - width_of(&name, ts::SMALL, crate::fonts::UI) - 6.0;
    let dir = if dir_room < 24.0 {
        String::new()
    } else {
        cut(&dir, dir_room, ts::CAPTION, crate::fonts::UI)
    };
    let mut line = row![
        text(f.status.to_string())
            .size(ts::SMALL)
            .font(crate::fonts::CODE)
            .color(letter_color)
            .width(12),
        container(
            row![
                text(name)
                    .size(ts::SMALL)
                    .color(if deleted { theme::dim() } else { theme::fg() })
                    .wrapping(Wrapping::None),
                text(dir)
                    .size(ts::CAPTION)
                    .color(theme::dim())
                    .wrapping(Wrapping::None),
            ]
            .spacing(6)
            .align_y(iced::Center)
        )
        .clip(true)
        .width(Fill),
    ]
    .spacing(4)
    .align_y(iced::Center);
    for (s, color) in stats {
        line = line.push(
            text(s)
                .size(ts::CAPTION)
                .font(crate::fonts::CODE)
                .color(color)
                .wrapping(Wrapping::None),
        );
    }
    let press = (!deleted).then(|| {
        super::heard::said(
            &f.rel,
            Message::History(HistoryMsg::OpenAt {
                sha: sha.to_string(),
                rel: f.rel.clone(),
            }),
        )
    });
    button(line)
        .style(theme::menu_row)
        .padding([3, 4])
        .width(Fill)
        .on_press_maybe(press)
        .into()
}

/// The working tree's changes, above the commits: a row that opens to the
/// files changed, each opened in its Diff.
fn changes_rows<'a>(app: &'a App, h: &'a HistoryView, lanes_w: f32) -> Element<'a, Message> {
    let mut changed: Vec<(&String, &char)> = app
        .proj
        .git_status
        .iter()
        .filter(|(rel, _)| {
            h.filter
                .path
                .as_ref()
                .is_none_or(|p| rel.as_str() == p || rel.starts_with(&format!("{p}/")))
        })
        .collect();
    // Not under words looked for, or an id: what is found is commits.
    if changed.is_empty() || h.filter.narrows() || h.filter.id.is_some() {
        return space().height(0).into();
    }
    // What git tracks first, then the files it does not: one real change
    // came last, under nine untracked build files.
    changed.sort_by_key(|(rel, letter)| (**letter == 'U', rel.as_str()));
    let room = (list_w(app) - lanes_w - 12.0 - 12.0 - 4.0 - 2.0).max(0.0);
    // On one line at any width: the count whole, the words cut with an
    // ellipsis — each wrapped on to two lines in a narrow sidebar.
    let count = trn!("1 file", "{n} files", changed.len());
    let words_room = (list_w(app)
        - lanes_w
        - ROW_PAD_R
        - 8.0
        - super::steady::width_of(&count, ts::SMALL, crate::fonts::UI)
        - crate::ui::SCROLLBAR_W)
        .max(0.0);
    // Laid out as a commit's row: its clock on the graph's first lane,
    // where the commits' dots and rail are, and its words where their
    // subjects begin — the clock stood off the rail, the words off the
    // subjects under them.
    let clock_left = LANE_PAD + LANE_W / 2.0 - CLOCK / 2.0;
    let head = button(
        row![
            space().width(clock_left),
            glyph::icon(Glyph::Clock, theme::accent(), CLOCK),
            space().width(lanes_w - clock_left - CLOCK),
            text(super::steady::cut(
                tr!("Uncommitted Changes"),
                words_room,
                ts::BODY,
                crate::fonts::UI
            ))
            .size(ts::BODY)
            .color(theme::fg())
            .wrapping(Wrapping::None),
            space().width(Fill),
            space().width(8),
            text(count)
                .size(ts::SMALL)
                .color(theme::dim())
                .wrapping(Wrapping::None),
        ]
        .align_y(iced::Center),
    )
    .style(theme::list_row(h.changes_open))
    .padding(Padding {
        top: 8.0,
        right: ROW_PAD_R,
        bottom: 8.0,
        left: 0.0,
    })
    .width(Fill)
    .on_press(super::heard::said(
        tr!("Uncommitted Changes"),
        Message::History(HistoryMsg::ToggleChanges),
    ));
    if !h.changes_open {
        return head.into();
    }
    let mut col = column![head].spacing(0);
    for (rel, letter) in changed {
        let color = match letter {
            'A' | 'U' => theme::success(),
            'D' => theme::danger(),
            _ => theme::accent(),
        };
        let gone = *letter == 'D';
        // A compiled or packed file (`__pycache__/*.pyc`, an image) has no
        // text to show: pressed, it closed what was open for "binary file"
        // and became a stop on the trail. Quiet and inert, it says why.
        let binary = binary_name(rel);
        // Its name, then its folder quieter — as a commit's files read —
        // each cut with an ellipsis.
        let (dir, name) = match rel.rsplit_once('/') {
            Some((dir, name)) => (format!("{dir}/"), name),
            None => (String::new(), rel.as_str()),
        };
        let name = super::steady::cut(name, room, ts::SMALL, crate::fonts::UI);
        let dir_room = room - super::steady::width_of(&name, ts::SMALL, crate::fonts::UI) - 6.0;
        let dir = if dir_room < 24.0 {
            String::new()
        } else {
            super::steady::cut(&dir, dir_room, ts::CAPTION, crate::fonts::UI)
        };
        let row = button(
            row![
                text(letter.to_string())
                    .size(ts::SMALL)
                    .font(crate::fonts::CODE)
                    .color(if binary { theme::dim() } else { color })
                    .width(12),
                text(name)
                    .size(ts::SMALL)
                    .color(if gone || binary {
                        theme::dim()
                    } else {
                        theme::fg()
                    })
                    .wrapping(Wrapping::None),
                text(dir)
                    .size(ts::CAPTION)
                    .color(theme::dim())
                    .wrapping(Wrapping::None),
            ]
            .spacing(4)
            .align_y(iced::Center),
        )
        .style(theme::menu_row)
        // Under the words above them, where a commit's files begin.
        .padding(Padding {
            top: 3.0,
            right: 12.0,
            bottom: 3.0,
            left: lanes_w,
        })
        .width(Fill)
        .on_press_maybe((!gone && !binary).then(|| {
            super::heard::said(rel, Message::History(HistoryMsg::OpenChanged(rel.clone())))
        }));
        col = col.push(if binary {
            // Why it opens nothing, in the tooltip every control's is
            // drawn in.
            super::toolbar::tip_wrapped(
                row,
                tr!("Binary file. Clew shows only text files.").to_string(),
                iced::widget::tooltip::Position::Bottom,
            )
        } else {
            row.into()
        });
    }
    col.into()
}

/// Whether `rel` names a file with no text to read — compiled, packed or
/// media — by its extension: the uncommitted list shows these without
/// reading them.
pub(crate) fn binary_name(rel: &str) -> bool {
    let Some((_, ext)) = rel.rsplit_once('.') else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "pyc"
            | "pyo"
            | "pyd"
            | "so"
            | "dylib"
            | "dll"
            | "exe"
            | "o"
            | "a"
            | "obj"
            | "lib"
            | "class"
            | "jar"
            | "war"
            | "wasm"
            | "zip"
            | "gz"
            | "tgz"
            | "bz2"
            | "xz"
            | "zst"
            | "7z"
            | "rar"
            | "png"
            | "jpg"
            | "jpeg"
            | "gif"
            | "webp"
            | "bmp"
            | "ico"
            | "tiff"
            | "pdf"
            | "woff"
            | "woff2"
            | "ttf"
            | "otf"
            | "mp3"
            | "mp4"
            | "wav"
            | "ogg"
            | "mov"
            | "db"
            | "sqlite"
            | "bin"
            | "onnx"
            | "pt"
            | "npy"
            | "pkl"
    )
}

/// The commit the search names by its id, found: above the list, to open.
/// A commit's row as the list's are — its dot on the first lane, its words
/// where their subjects begin: it stood 12 in from the panel's edge with no
/// dot, a row of another list.
fn by_id_row<'a>(app: &'a App, h: &'a HistoryView, lanes_w: f32) -> Element<'a, Message> {
    let Some((_, Ok(Some(d)))) = &h.by_id else {
        return space().height(0).into();
    };
    // Already in the list: it is there.
    if h.commits.iter().any(|c| c.sha == d.sha) {
        return space().height(0).into();
    }
    let found = LogCommit {
        sha: d.sha.clone(),
        parents: d.parents.clone(),
        author: d.author.clone(),
        time: d.time,
        subject: d.message.lines().next().unwrap_or("").to_string(),
        refs: Vec::new(),
    };
    let open = h.open.as_deref() == Some(d.sha.as_str());
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |t| t.as_secs() as i64);
    let room = (list_w(app) - lanes_w - ROW_PAD_R - 2.0).max(0.0);
    let head = commit_row(&found, &GraphRow::default(), lanes_w, room, open, now);
    if !open {
        return head;
    }
    column![
        head,
        container(detail_of(
            d,
            room,
            now,
            subject_cut(&found.subject, room),
            &[]
        ))
        .padding(Padding {
            top: 2.0,
            right: ROW_PAD_R,
            bottom: 10.0,
            left: lanes_w,
        })
    ]
    .into()
}

/// The lanes beside a commit (`commit`), or carried down beside its opened
/// detail.
fn canvas_of<'a>(g: &GraphRow, commit: bool, width: f32, height: Length) -> Element<'a, Message> {
    iced::widget::canvas(Lanes {
        row: g.clone(),
        commit,
    })
    .width(width)
    .height(height)
    .into()
}

/// A lane's colour: the charts' series, each ink once, in the theme's own
/// palette — two lanes of six were fixed colours the theme never chose,
/// the same in light and dark.
fn lane_color(i: usize) -> iced::Color {
    let inks = theme::series_distinct();
    inks[i % inks.len()]
}

struct Lanes {
    row: GraphRow,
    commit: bool,
}

impl iced::widget::canvas::Program<Message> for Lanes {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: iced::Rectangle,
        _cursor: iced::advanced::mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        use iced::widget::canvas::{Frame, LineCap, LineDash, Path, Stroke};
        let mut frame = Frame::new(renderer, bounds.size());
        let x = |c: usize| LANE_PAD + LANE_W / 2.0 + c as f32 * LANE_W;
        let shown = |c: usize| c < MAX_LANES;
        let h = bounds.height;
        let dashed = self.row.dashed;
        let pen = |color: iced::Color| {
            let pen = Stroke::default()
                .with_width(1.6)
                .with_color(color)
                .with_line_cap(LineCap::Round);
            // Commits a filter left out lie between: the line says so.
            if dashed {
                Stroke {
                    line_dash: LineDash {
                        segments: &[2.0, 4.0],
                        offset: 0,
                    },
                    ..pen.with_line_cap(LineCap::Butt)
                }
            } else {
                pen
            }
        };
        let p = iced::Point::new;
        if !self.commit {
            for &(c, color) in &self.row.below {
                if shown(c) {
                    frame.stroke(
                        &Path::line(p(x(c), 0.0), p(x(c), h)),
                        pen(lane_color(color)),
                    );
                }
            }
            return vec![frame.into_geometry()];
        }
        let mid = DOT_Y.min(h);
        let col = self.row.col.min(MAX_LANES - 1);
        // A line between two columns bends halfway: down, across, down.
        let bend = |from: (f32, f32), to: (f32, f32)| {
            Path::new(|b| {
                b.move_to(p(from.0, from.1));
                let half = (from.1 + to.1) / 2.0;
                b.bezier_curve_to(p(from.0, half), p(to.0, half), p(to.0, to.1));
            })
        };
        for &(c, color) in &self.row.through {
            if shown(c) {
                frame.stroke(
                    &Path::line(p(x(c), 0.0), p(x(c), h)),
                    pen(lane_color(color)),
                );
            }
        }
        for &(c, color) in &self.row.into {
            let c = c.min(MAX_LANES - 1);
            frame.stroke(&bend((x(c), 0.0), (x(col), mid)), pen(lane_color(color)));
        }
        for &(c, color) in &self.row.out {
            let c = c.min(MAX_LANES - 1);
            frame.stroke(&bend((x(col), mid), (x(c), h)), pen(lane_color(color)));
        }
        let dot = Path::circle(p(x(col), mid), 4.0);
        frame.fill(&dot, lane_color(self.row.color));
        frame.stroke(
            &dot,
            Stroke::default().with_width(1.5).with_color(theme::bg()),
        );
        vec![frame.into_geometry()]
    }
}

#[cfg(test)]
mod tests {
    use super::reflow;

    /// A body's paragraphs read as prose, git's 72-column breaks joined; a
    /// list keeps its lines.
    #[test]
    fn a_commit_body_is_reflowed_but_lists_are_kept() {
        let body = "Tax the discounted amount, not the\nsubtotal before it.\n\n- one\n- two";
        assert_eq!(
            reflow(body),
            "Tax the discounted amount, not the subtotal before it.\n\n- one\n- two"
        );
        assert_eq!(reflow("1. first\n2. second"), "1. first\n2. second");
        // Trailers keep a line each.
        let trailers = "Fix it.\n\nSigned-off-by: A <a@x>\nReviewed-by: B <b@x>";
        assert_eq!(reflow(trailers), trailers);
    }
}
