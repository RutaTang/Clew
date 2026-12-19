//! What of a LaTeX file is printed as it is written: its letters, for the
//! places of one to be found in the other ([`crate::printed`]).

use std::ops::Range;

use super::outline::{cites, is_label, refers};
use super::read::{Piece, Reading, section_level};
use crate::printed::{Letters, Shape};

/// The environments that draw: what they print is in braces, a node's label,
/// the name of an axis, and all else is how it is drawn. (Those that set
/// their cells, `tikzcd`, or a tree's, `forest`, are not among them.)
const DRAWS: [&str; 8] = [
    "tikzpicture",
    "pgfpicture",
    "circuitikz",
    "pspicture",
    "picture",
    "overpic",
    "axis",
    "gnuplot",
];

/// Adds the letters of `source` to `out`, and gives its shape.
pub(crate) fn letters(source: &str, out: &mut Letters) -> Shape {
    let reading = Reading::new(source);
    let mut shape = Shape::default();
    for environment in &reading.environments {
        if reading.name(environment) != "document" {
            let bytes = reading.span(&(environment.begin..environment.after));
            shape.blocks.push(bytes.start as u32..bytes.end as u32);
        }
    }
    let mut sections = Vec::new();
    // The heading being read: the brace that ends it, and its first letter.
    let mut heading: Option<(usize, u32)> = None;
    // How many braces are open, and the drawing being read: the token after
    // it, and how many were where it begins.
    let mut open = 0;
    let mut drawing: Option<(usize, usize)> = None;
    let mut at = 0;
    while at < reading.tokens.len() {
        let token = reading.tokens[at];
        let mut next = at + 1;
        drawing = drawing.filter(|&(after, _)| at < after);
        match token.piece {
            Piece::Text if drawing.is_some_and(|(_, outside)| open <= outside) => {}
            Piece::Text | Piece::Raw => {
                out.push_text(&source[token.start..token.end], token.start);
            }
            Piece::Open => open += 1,
            Piece::Command => {
                let name = reading.command(at);
                let begun = reading.begun(at).filter(|_| drawing.is_none());
                let draws = |name: &str| DRAWS.contains(&name.trim_end_matches('*'));
                if let Some(e) = begun.filter(|e| draws(reading.name(e))) {
                    drawing = Some((e.after, open));
                }
                if let Some(title) = title(&reading, at, name) {
                    sections.push(token.start as u32);
                    heading = Some((title.end, out.len() as u32));
                    next = title.start;
                } else if let Some(after) = unprinted(&reading, at, name) {
                    next = after;
                } else if let Some(sign) = super::symbols::sign(name) {
                    for letter in sign.chars() {
                        out.push(letter, token.start as u32);
                    }
                }
            }
            Piece::Close => {
                open = open.saturating_sub(1);
                if let Some((_, begun)) = heading.take_if(|(end, _)| *end <= at) {
                    shape.headings.push(begun..out.len() as u32);
                }
            }
            _ => {}
        }
        at = next.max(at + 1);
    }
    shape.sections(sections, source.len() as u32);
    shape
}

/// The title of the section the command `name`, at `at`, begins: from the
/// brace that opens it to the one that ends it. What its contents call it
/// instead, in brackets, is left out.
fn title(reading: &Reading, at: usize, name: &str) -> Option<Range<usize>> {
    section_level(name)?;
    let mut arguments = reading.arguments(at);
    arguments.star();
    while arguments.option().is_some() {}
    let title = arguments.short()?;
    Some(title.open..title.close)
}

/// The token after the command `name`, at `at`, and those of its arguments
/// that are no text: a key, the name of a file, a length. `None` for one that
/// has none of them.
fn unprinted(reading: &Reading, at: usize, name: &str) -> Option<usize> {
    let count = match name {
        // (Its label in brackets: what it says is in the braces.)
        "hyperref" => 0,
        "begin" | "end" | "input" | "include" | "includeonly" | "subfile" | "import"
        | "includegraphics" | "includesvg" | "includepdf" | "graphicspath" | "usepackage"
        | "RequirePackage" | "documentclass" | "bibliography" | "bibliographystyle"
        | "addbibresource" | "usetikzlibrary" | "usetheme" | "usecolortheme" | "usefonttheme"
        | "pagestyle" | "thispagestyle" | "pagenumbering" | "vspace" | "hspace" | "index"
        | "color" | "textcolor" | "colorbox" | "href" | "hypertarget" | "hyperlink"
        | "stepcounter" | "refstepcounter" | "newcounter" | "theoremstyle" | "phantom"
        | "hphantom" | "vphantom" | "lstinputlisting" | "tikzset" | "pgfplotsset"
        | "captionsetup" | "hypersetup" | "geometry" | "fontfamily" | "foreignlanguage"
        | "selectlanguage" => 1,
        "fontsize" | "setlength" | "addtolength" | "setcounter" | "addtocounter" | "rule"
        | "inputminted" | "fcolorbox" | "definecolor" => 2,
        _ if is_label(name) || cites(name) || refers(name) => 1,
        _ => return None,
    };
    let mut arguments = reading.arguments(at);
    arguments.star();
    while arguments.option().is_some() {}
    for _ in 0..count {
        if arguments.group().is_none() {
            break;
        }
    }
    Some(arguments.at)
}
