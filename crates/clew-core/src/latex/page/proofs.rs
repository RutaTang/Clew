//! Derivations, as logic papers draw them — `bussproofs`, `ebproof`,
//! `mathpartir` — as TeX any typesetter sets: each step's premises over a
//! line, and what they give under it.

use std::ops::Range;

use super::super::read::{Group, Piece, Reading};
use super::{File, Writer, inside};
use crate::passages::page::trimmed;

/// How many derivations stand side by side at most, waiting for the step
/// that joins them.
const WIDEST: usize = 64;

/// What a command of a derivation's does.
enum Step {
    /// A premise.
    Premise,
    /// What so many of those before it give.
    Gives(usize),
    /// The same, its steps between left out.
    Left,
    /// The name of the step after it, at its right or its left.
    Name,
    /// Whether the step after it has a line.
    Line(bool),
    /// How it is drawn.
    Set,
    Ends,
}

fn step(command: &str) -> Option<Step> {
    let bare = command.strip_suffix('C').unwrap_or(command);
    Some(match bare {
        "Axiom" | "AX" | "hypo" => Step::Premise,
        "UnaryInf" | "UI" => Step::Gives(1),
        "BinaryInf" | "BI" => Step::Gives(2),
        "TrinaryInf" | "TI" => Step::Gives(3),
        "QuaternaryInf" => Step::Gives(4),
        "QuinaryInf" => Step::Gives(5),
        "Deduce" | "ellipsis" => Step::Left,
        "RightLabel" | "RL" | "LeftLabel" | "LL" => Step::Name,
        "noLine" => Step::Line(false),
        "singleLine" | "doubleLine" | "solidLine" | "dashedLine" | "dottedLine" => Step::Line(true),
        "alwaysNoLine"
        | "alwaysSingleLine"
        | "alwaysDoubleLine"
        | "alwaysSolidLine"
        | "alwaysDashedLine"
        | "rootAtTop"
        | "rootAtBottom"
        | "alwaysRootAtTop"
        | "alwaysRootAtBottom"
        | "normalAlignProof"
        | "centerAlignProof"
        | "bottomAlignProof"
        | "kernHyps"
        | "insertBetweenHyps"
        | "defaultHypSeparation"
        | "def" => Step::Set,
        "DisplayProof" | "DP" => Step::Ends,
        _ => return None,
    })
}

/// Whether a derivation begins at the command `name`.
pub(super) fn begins(name: &str) -> bool {
    matches!(
        name,
        "AxiomC" | "Axiom" | "AXC" | "AX" | "hypo" | "bottomAlignProof" | "centerAlignProof"
    )
}

impl Writer<'_> {
    /// The derivation that begins at token `at` and ends before `end`, as
    /// TeX, and the token after it.
    pub(super) fn derivation(
        &mut self,
        f: &File,
        at: usize,
        end: usize,
    ) -> Option<(String, usize)> {
        let r = &f.r;
        let mut trees: Vec<String> = Vec::new();
        let (mut name, mut line) = (String::new(), true);
        let mut at = at;
        while at < end {
            let command = r.command(at);
            if command.is_empty() {
                match r.tokens[at].piece {
                    Piece::Text if r.text(at).trim().is_empty() => {}
                    Piece::Comment | Piece::Blank | Piece::Open | Piece::Close => {}
                    _ => break,
                }
                at += 1;
                continue;
            }
            // (`\infer2[L]{C}` of ebproof's.)
            let mut arguments = r.arguments(at);
            let mut gives = None;
            if command == "infer" {
                let set = arguments.option().map_or("", |g| r.inside(g));
                if let Ok(count) = r.text(arguments.at).trim().parse() {
                    arguments.at += 1;
                    gives = Some(Step::Gives(count));
                    if let Some(label) = arguments.option() {
                        name = self.tex(f, inside(label));
                    }
                    line = !set.contains("no rule");
                }
            }
            let Some(step) = gives.or_else(|| step(command)) else {
                break;
            };
            match step {
                Step::Ends => {
                    at = arguments.at;
                    break;
                }
                Step::Set => while arguments.group().is_some() {},
                Step::Line(one) => line = one,
                Step::Name => name = self.said(f, &mut arguments.at, at)?,
                Step::Premise => {
                    let said = self.said(f, &mut arguments.at, at)?;
                    trees.push(said);
                }
                Step::Left => {
                    let said = self.said(f, &mut arguments.at, at)?;
                    let above = trees.pop().filter(|above| !above.is_empty());
                    let above = above.map_or(String::new(), |above| format!("{above}\\\\ "));
                    trees.push(format!(
                        "\\begin{{array}}{{c}}{above}\\vdots\\\\ {said}\\end{{array}}"
                    ));
                    name.clear();
                }
                Step::Gives(count) => {
                    let said = self.said(f, &mut arguments.at, at)?;
                    let from = trees.len().checked_sub(count.max(1))?;
                    let above = trees.split_off(from).join("\\qquad ");
                    let mut made = match std::mem::replace(&mut line, true) {
                        true => format!("\\dfrac{{{above}}}{{{said}}}"),
                        false => format!("\\genfrac{{}}{{}}{{0pt}}{{0}}{{{above}}}{{{said}}}"),
                    };
                    let name = std::mem::take(&mut name);
                    if !name.trim().is_empty() {
                        made = format!("{made}\\;{{\\scriptstyle {name}}}");
                    }
                    trees.push(made);
                }
            }
            if trees.len() > WIDEST {
                return None;
            }
            at = arguments.at.max(at + 1);
        }
        let tex = trees.join("\\qquad ");
        (!tex.trim().is_empty()).then_some((tex, at.min(end)))
    }

    /// What a step says: its group, or the formula after it
    /// (`\Axiom$A \fCenter B$`).
    fn said(&mut self, f: &File, after: &mut usize, command: usize) -> Option<String> {
        let r = &f.r;
        let mut arguments = r.arguments(command);
        if arguments.at < *after {
            arguments.at = *after;
        }
        while arguments.option().is_some() {}
        if let Some(group) = arguments.group() {
            *after = arguments.at;
            return Some(self.in_words(f, group));
        }
        let mut open = arguments.at;
        while r
            .tokens
            .get(open)
            .is_some_and(|t| t.piece == Piece::Text && r.text(open).trim().is_empty())
        {
            open += 1;
        }
        let close = *f.formulas.get(&open)?;
        *after = close + 1;
        Some(self.tex(f, open + 1..close).replace("\\fCenter", "\\;"))
    }

    /// A step's words in a formula: the formula, where they are one.
    fn in_words(&mut self, f: &File, group: Group) -> String {
        let r = &f.r;
        let solid: Vec<usize> = inside(group)
            .filter(|&t| r.tokens[t].piece != Piece::Comment && !r.text(t).trim().is_empty())
            .collect();
        match solid.as_slice() {
            [] => String::new(),
            [open, .., close] if f.formulas.get(open) == Some(close) => {
                self.tex(f, open + 1..*close)
            }
            _ => {
                let words = self.tex(f, inside(group));
                format!("\\text{{{}}}", trimmed(&words))
            }
        }
    }

    /// `\inferrule*[right=R]{A \\ B}{C}`, and the others that are given all
    /// at once; with the token after it.
    pub(super) fn rule(&mut self, f: &File, at: usize, end: usize) -> Option<(String, usize)> {
        let r = &f.r;
        let mut arguments = r.arguments(at);
        arguments.star();
        let label = arguments.option();
        let first = arguments.group().filter(|g| g.close < end)?;
        let second = arguments.group().filter(|g| g.close < end)?;
        // `proof`'s says what is given first.
        let (above, below) = match r.command(at) {
            "infer" | "deduce" => (second, first),
            _ => (first, second),
        };
        let premises: Vec<String> = apart(f, inside(above))
            .into_iter()
            .map(|premise| trimmed(&self.tex(f, premise)).to_string())
            .filter(|premise| !premise.is_empty())
            .collect();
        let gives = self.tex(f, inside(below));
        let above = premises.join("\\qquad ");
        let mut out = format!("\\dfrac{{{above}}}{{{}}}", trimmed(&gives));
        if let Some(label) = label {
            let said = self.tex(f, inside(label));
            let name = said.split_once('=').map_or(said.as_str(), |(_, name)| name);
            let name = name.split(',').next().unwrap_or("").trim();
            if !name.is_empty() && !name.ends_with(|c: char| c.is_ascii_digit()) {
                out.push_str(&format!("\\;\\text{{{name}}}"));
            }
        }
        Some((out, arguments.at))
    }
}

/// The tokens `range` cut at what stands between premises: `\\`, or `&`.
fn apart(f: &File, range: Range<usize>) -> Vec<Range<usize>> {
    let r = &f.r;
    let mut out = Vec::new();
    let (mut at, mut from) = (range.start, range.start);
    let mut begun = 0usize;
    while at < range.end {
        match (r.tokens[at].piece, r.command(at)) {
            (Piece::Open, _) => {
                if let Some(close) = r.pair(at).filter(|&c| c < range.end) {
                    at = close;
                }
            }
            (_, "begin") => begun += 1,
            (_, "end") => begun = begun.saturating_sub(1),
            (Piece::Align, _) | (_, "\\" | "and") if begun == 0 => {
                out.push(from..at);
                from = at + 1;
            }
            _ => {}
        }
        at += 1;
    }
    out.push(from..range.end);
    out
}

/// What draws the diagram `tex` is, or holds: a picture only a run of TeX
/// shows.
pub(super) fn drawn(tex: &str) -> Option<&'static str> {
    const BY: &[(&str, &str)] = &[
        ("\\begin{tikz", "TikZ"),
        ("\\tikz", "TikZ"),
        ("\\xymatrix", "XY-pic"),
        ("\\xygraph", "XY-pic"),
        ("\\begin{xy", "XY-pic"),
        ("\\diagram", "XY-pic"),
        ("\\begin{picture", "Picture"),
        ("\\begin{forest", "Forest"),
    ];
    let begins = |begins: &str| {
        tex.match_indices(begins).any(|(at, _)| {
            let goes_on = tex[at + begins.len()..].starts_with(|c: char| c.is_ascii_alphabetic());
            begins.contains('{') || !goes_on
        })
    };
    BY.iter().find(|(by, _)| begins(by)).map(|(_, by)| *by)
}

/// Whether a drawing set so is drawn over the page, at what is in it.
pub(super) fn over_the_page(options: &str) -> bool {
    options.contains("overlay") || options.contains("remember picture")
}

/// The token after the `\tikz` at `at`, where that only marks a place in a
/// formula, or points at one, and what is left of the piece it ends in.
pub(super) fn pointer<'a>(r: &Reading<'a>, at: usize, end: usize) -> Option<(&'a str, usize)> {
    let mut arguments = r.arguments(at);
    let options = arguments.option()?;
    if !over_the_page(r.inside(options)) {
        return None;
    }
    if let Some(drawing) = arguments.group() {
        return (drawing.close < end).then_some(("", drawing.close + 1));
    }
    let mut at = arguments.at;
    while at < end {
        match r.tokens[at].piece {
            Piece::Open => at = r.pair(at)?,
            Piece::Text => {
                if let Some((_, rest)) = r.text(at).split_once(';') {
                    return Some((rest, at + 1));
                }
            }
            _ => {}
        }
        at += 1;
    }
    None
}
