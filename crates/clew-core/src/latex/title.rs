//! What a LaTeX document calls itself.

use super::plain_text;
use super::read::{Piece, Reading};

/// The commands a document gives its title to: LaTeX's own, and those of
/// the classes of theses and papers.
const TITLES: [&str; 12] = [
    "title",
    "icmltitle",
    "thesistitle",
    "papertitle",
    "maintitle",
    "doctitle",
    "booktitle",
    "reporttitle",
    "ctitle",
    "cntitle",
    "zhtitle",
    "etitle",
];

/// The title of the document that begins with `head`, in plain words:
/// `\title{…}`, or, where its class is told it among other things, the
/// `title = {…}` of its preamble.
pub(crate) fn title(head: &str) -> Option<String> {
    let reading = Reading::new(head);
    let all = 0..reading.tokens.len();
    let by_command = all
        .filter(|&at| TITLES.contains(&reading.command(at)))
        .find_map(|at| {
            let mut arguments = reading.arguments(at);
            arguments.option();
            let group = arguments.group().filter(|_| !reading.in_definition(at))?;
            said(reading.inside(group))
        });
    by_command.or_else(|| by_key(&reading))
}

/// The preamble's first `title = {…}`, `pdftitle={…}` too.
fn by_key(reading: &Reading) -> Option<String> {
    let body = reading
        .environments
        .iter()
        .find(|e| reading.name(e) == "document");
    let preamble = 0..body.map_or(reading.tokens.len(), |body| body.begin);
    let opens = preamble.filter(|&at| reading.tokens[at].piece == Piece::Open);
    opens
        .filter(|&at| at > 0 && !reading.in_definition(at))
        .find_map(|open| {
            let before = &reading.source[..reading.tokens[open].start];
            let key = before.trim_end().strip_suffix('=')?.trim_end();
            let named = key.rsplit(|c: char| !c.is_ascii_alphanumeric()).next()?;
            let close = reading
                .pair(open)
                .filter(|_| TITLES.contains(&named) || named == "pdftitle")?;
            said(&reading.source[reading.tokens[open].end..reading.tokens[close].start])
        })
}

/// `words` in plain words, where they are any.
fn said(words: &str) -> Option<String> {
    Some(plain_text(words)).filter(|words| !words.is_empty())
}
