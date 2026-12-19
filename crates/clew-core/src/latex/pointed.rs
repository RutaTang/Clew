//! What stands at a place of a LaTeX file ([`crate::passages::pointed`]).

use super::outline::{is_label, loaded, references};
use super::read::{self, Reading};
use crate::passages::pointed::{Pointed, What, environment, reference_at};

/// What stands at byte `at` of `source`, the innermost first.
pub fn pointed(source: &str, at: usize) -> Vec<Pointed> {
    let reading = Reading::new(source);
    let mut out = Vec::new();
    out.extend(reference_at(references(&reading), at, |r| r.name.len()));
    if out.is_empty() {
        out.extend(named(&reading, at));
    }
    out.extend(formula(&reading, at));
    out
}

/// A label, a file, a picture or an environment named at byte `at`.
fn named(reading: &Reading, at: usize) -> Option<Pointed> {
    if let Some(file) = loaded(reading).into_iter().find(|f| f.name.contains(&at)) {
        return Some(Pointed {
            at: file.name,
            what: What::File(file.module),
        });
    }
    // What the group it stands in is given to.
    let token = reading.tokens.partition_point(|t| t.end <= at);
    let command = (token.saturating_sub(NEAR)..=token)
        .rev()
        .find(|&t| !reading.command(t).is_empty())?;
    let mut arguments = reading.arguments(command);
    while arguments.option().is_some() {}
    let group = arguments.short()?;
    let bytes = reading.bytes(group);
    if !bytes.contains(&at) {
        return None;
    }
    let text = &reading.source[bytes.clone()];
    let start = bytes.start + (text.len() - text.trim_start().len());
    let written = start..start + text.trim().len();
    let name = text.trim();
    if name.is_empty() || name.contains(['#', '\\', '{']) {
        return None;
    }
    let what = match reading.command(command) {
        "begin" | "end" => return Some(environment(name, written)),
        "includegraphics" | "includesvg" => What::Picture(name.to_string()),
        label if is_label(label) => What::Label(name.to_string()),
        _ => return None,
    };
    Some(Pointed { at: written, what })
}

/// How many pieces before a name the command it is given to is looked for.
const NEAR: usize = 24;

/// The formula around byte `at`: the outermost environment of one, where
/// several are in each other.
fn formula(reading: &Reading, at: usize) -> Option<Pointed> {
    let bytes = |token: usize| {
        reading
            .tokens
            .get(token)
            .map_or(reading.source.len(), |t| t.start)
    };
    let environment = reading
        .environments
        .iter()
        .filter(|e| e.closed && read::is_math(reading.name(e)))
        .map(|e| bytes(e.begin)..reading.tokens[e.after - 1].end)
        .find(|written| written.contains(&at));
    if let Some(written) = environment {
        return Some(Pointed {
            at: written.clone(),
            what: What::Formula {
                inside: written,
                inline: false,
            },
        });
    }
    let formula = reading
        .formulas
        .iter()
        .find(|f| (reading.tokens[f.open].start..reading.tokens[f.close].end).contains(&at))?;
    let inside = reading.bytes(*formula);
    if reading.source[inside.clone()].trim().is_empty() {
        return None;
    }
    Some(Pointed {
        at: reading.tokens[formula.open].start..reading.tokens[formula.close].end,
        what: What::Formula {
            inside,
            inline: matches!(reading.text(formula.open), "$" | "\\("),
        },
    })
}
