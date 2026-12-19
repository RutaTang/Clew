//! What a LaTeX file sets apart from its text, and the terms it declares
//! for a package to list ([`crate::passages::terms`]).

use super::read::{Group, Piece, Reading, option_value};
use crate::passages::terms::{DEFINES, Mark, Marked};

/// The words `source` marks, and the terms it declares.
pub(crate) fn marked(source: &str) -> Marked {
    let reading = Reading::new(source);
    let mut out = Marked::default();
    // (A bold letter in a formula is a vector.)
    let mut formulas = reading.formulas.iter().peekable();
    for at in 0..reading.tokens.len() {
        while formulas.next_if(|f| f.close <= at).is_some() {}
        let name = reading.command(at);
        if name.is_empty()
            || formulas.peek().is_some_and(|f| f.open < at)
            || reading.in_definition(at)
        {
            continue;
        }
        let defines = DEFINES.contains(&name);
        if defines || matches!(name, "emph" | "textbf" | "textit" | "textsl") {
            if let Some(group) = reading.arguments(at).short() {
                out.marks.push(Mark {
                    text: reading.bytes(group),
                    defines,
                });
            }
        } else if matches!(name, "em" | "it" | "bf" | "sl")
            && at > 0
            && reading.tokens[at - 1].piece == Piece::Open
            && let Some(close) = reading.pair(at - 1).filter(|&close| close > at + 1)
        {
            // `{\em so}`
            out.marks.push(Mark {
                text: reading.span(&(at + 1..close)),
                defines: false,
            });
        } else if let Some((name, said)) = declared(&reading, at) {
            out.declared.push((reading.tokens[at].start, name, said));
        }
    }
    out
}

/// The term the command at `at` declares: its name, and what it is, as they
/// are written.
fn declared(reading: &Reading, at: usize) -> Option<(String, String)> {
    let mut arguments = reading.arguments(at);
    let words = |group: Group| reading.source[reading.bytes(group)].to_string();
    let given = |group: Group, keys: &[&str]| {
        option_value(reading, group, keys).map(|value| reading.source[value].to_string())
    };
    match reading.command(at) {
        // `\newacronym[options]{key}{GCD}{Greatest Common Divisor}`
        "newacronym" | "newabbreviation" => {
            arguments.option();
            arguments.group()?;
            Some((words(arguments.group()?), words(arguments.group()?)))
        }
        // `\acro{GCD}[short]{Greatest Common Divisor}`
        "acro" | "acrodef" | "newacro" => {
            let key = arguments.group()?;
            let short = arguments.option().unwrap_or(key);
            Some((words(short), words(arguments.group()?)))
        }
        // `\DeclareAcronym{gcd}{short = GCD, long = Greatest Common Divisor}`
        "DeclareAcronym" => {
            arguments.group()?;
            let of = arguments.group()?;
            Some((given(of, &["short"])?, given(of, &["long"])?))
        }
        // `\newglossaryentry{field}{name = field, description = {…}}`
        "newglossaryentry" => {
            arguments.group()?;
            let of = arguments.group()?;
            Some((given(of, &["name"])?, given(of, &["description"])?))
        }
        "longnewglossaryentry" => {
            arguments.group()?;
            let of = arguments.group()?;
            Some((given(of, &["name"])?, words(arguments.group()?)))
        }
        _ => None,
    }
}
