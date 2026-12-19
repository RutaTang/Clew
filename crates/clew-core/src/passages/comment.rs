//! What the comment above a command of LaTeX's, or a function of Typst's,
//! says of it, as Markdown for who looks it up.
//!
//! Typst's tools read the `///` lines above a function, in Typst's own
//! markup, with a line for each parameter; LaTeX has no such comment, and
//! many write plain ones in Typst too. So where nothing says which comment
//! is meant for a reader, it is the one right above — less the rules drawn
//! in it, and less the code put aside there, which says nothing of what
//! follows it.

use super::page::{Alone, Much, Words};
use crate::highlight::Lang;

/// The most lines of a comment that are read.
const MOST_LINES: usize = 400;

/// What is said of the definition under line `end` (counted from 0) of
/// `lines`.
pub(crate) fn above(lines: &[&str], end: usize, lang: Lang) -> Option<String> {
    let run = |mark: &str| -> Vec<&str> {
        let lines = lines
            .get(..=end)
            .unwrap_or_default()
            .iter()
            .rev()
            .take(MOST_LINES);
        let mut run: Vec<&str> = lines
            .map_while(|line| line.trim_start().strip_prefix(mark))
            .collect();
        run.reverse();
        run
    };
    let said = match lang {
        Lang::Typst => match run("///") {
            marked if !marked.is_empty() => marked_up(&marked),
            _ => plain(&run("//"), lang),
        },
        _ => plain(&run("%"), lang),
    };
    let said = said.trim();
    (!said.is_empty()).then(|| said.to_string())
}

/// A comment in Typst's markup: its parameters (`- fill (color): The
/// colour.`) and what it gives back (`-> content`) as every language's are
/// shown, and its formulas as TeX.
fn marked_up(comment: &[&str]) -> String {
    let mut text = String::new();
    // Its own sections list other things the same way: the keys of a style.
    let (mut sections, mut listed) = (false, false);
    let mut code = false;
    for line in comment {
        let line = line.strip_prefix(' ').unwrap_or(line);
        let bare = line.trim();
        if bare.starts_with("```") {
            // (`example` is how one of those tools has its result drawn.)
            let example = !code && matches!(bare, "```example" | "```");
            // (One begun and ended in its one line has nothing after it.)
            let whole = bare.len() > 3 && bare.ends_with("```");
            code = !code && !whole;
            text.push_str(if example { "```typst" } else { line });
            text.push('\n');
            continue;
        }
        if code {
            text.push_str(line);
            text.push('\n');
            continue;
        }
        sections |= bare.starts_with("= ") || bare.starts_with("== ");
        if let Some(given) = parameter(bare) {
            if !sections && !listed {
                text.push_str("\n*Parameters*\n\n");
                listed = true;
            }
            text.push_str(&given);
        } else if let Some(gives) = bare.strip_prefix("->") {
            let (of, words) = gives.trim().split_once(' ').unwrap_or((gives.trim(), ""));
            text.push_str(&format!("\n*Returns*\n\n`{of}`"));
            if !words.is_empty() {
                text.push_str(&format!(": {}", words.trim_start_matches([':', ' '])));
            }
        } else {
            text.push_str(line);
        }
        text.push('\n');
    }
    let commands = crate::typst::Commands::default();
    let page = crate::typst::page(&text, &commands, &Alone, Much::All);
    page.with(|formula| match formula.inline {
        true => format!("${}$", formula.tex),
        false => format!("$$\n{}\n$$", formula.tex),
    })
}

/// A parameter's line, its name in code's face: `name (type, type) = value:
/// what it is`.
fn parameter(line: &str) -> Option<String> {
    let rest = line.strip_prefix("- ")?.trim_start();
    let is_name = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '.');
    let name = &rest[..rest.find(|c| !is_name(c))?];
    let after = rest[name.len()..].trim_start();
    let (types, after) = match after.strip_prefix('(') {
        Some(of) => of.split_once(')')?,
        None => ("", after),
    };
    let (value, words) = match after.trim_start().strip_prefix('=') {
        Some(of) => of
            .split_once(": ")
            .or(of.strip_suffix(':').map(|of| (of, "")))?,
        None => ("", after.trim_start().strip_prefix(':')?),
    };
    if name.is_empty() {
        return None;
    }
    let mut of: Vec<String> = types
        .split(',')
        .map(|of| of.trim().to_string())
        .filter(|of| !of.is_empty())
        .collect();
    if !value.trim().is_empty() {
        of.push(format!("default `{}`", value.trim()));
    }
    let of = match of.is_empty() {
        true => String::new(),
        false => format!(" ({})", of.join(", ")),
    };
    let words = match words.trim() {
        "" => String::new(),
        words => format!(": {words}"),
    };
    Some(format!("- `{name}`{of}{words}"))
}

/// A comment of words alone: its paragraphs, with what it lists, and each
/// way to use it, on lines of their own.
fn plain(comment: &[&str], lang: Lang) -> String {
    let mut parts: Vec<Words> = vec![Words::default()];
    // Lines of more than one put aside, until their braces close.
    let mut open = 0;
    for line in comment {
        let line = unruled(line);
        if open > 0 || is_put_aside(line, lang) {
            let opens = line.matches(['{', '(', '[']).count();
            let closes = line.matches(['}', ')', ']']).count();
            open = (open + opens).saturating_sub(closes);
            parts.push(Words::default());
            continue;
        }
        let item = line.strip_prefix("- ").or_else(|| line.strip_prefix("* "));
        let first = line.split(' ').next().unwrap_or("");
        // (`Usage: \name{…}`, and a use by itself.)
        let headed =
            first.len() > 2 && first.ends_with(':') && first.starts_with(char::is_uppercase);
        let begins = line.is_empty() || item.is_some() || headed || line.starts_with('\\');
        if begins && parts.last().is_some_and(|part| !part.text.is_empty()) {
            parts.push(Words::default());
        }
        let Some(part) = parts.last_mut() else {
            continue;
        };
        if item.is_some() {
            part.put("- ");
        }
        part.space();
        say(item.unwrap_or(line).trim(), lang, part);
    }
    let parts = parts
        .iter()
        .map(|part| part.text.trim())
        .filter(|part| !part.is_empty());
    parts.collect::<Vec<_>>().join("\n\n")
}

/// A comment's line without the signs a title in it is drawn between:
/// `%%% Paths %%%`, `══ Cover ══`, a rule.
fn unruled(line: &str) -> &str {
    let line = line.trim_matches(|c: char| c == '%' || c.is_whitespace());
    let line = &line[ruled(line.chars())..];
    line[..line.len() - ruled(line.chars().rev())].trim()
}

/// How much of a line that begins with `letters` is a rule, in bytes: one
/// sign a few times over.
fn ruled(mut letters: impl Iterator<Item = char>) -> usize {
    let Some(first) = letters.next() else {
        return 0;
    };
    let is_text = |c: char| c.is_alphanumeric() || c.is_whitespace();
    if is_text(first) || "{}()[]\\$\"'`.".contains(first) {
        return 0;
    }
    let many = 1 + letters.take_while(|c| *c == first).count();
    let is_rule = many >= 3 || (many == 2 && "═─━=".contains(first));
    if is_rule { many * first.len_utf8() } else { 0 }
}

/// Whether a comment's `line` is code its author put aside.
fn is_put_aside(line: &str, lang: Lang) -> bool {
    let only_closes = !line.is_empty() && line.chars().all(|c| "{}()[],;".contains(c));
    if only_closes {
        return true;
    }
    if lang != Lang::Typst {
        let Some(command) = line.strip_prefix('\\') else {
            return false;
        };
        let is_name = |c: char| c.is_ascii_alphabetic() || c == '@';
        let name = command
            .find(|c| !is_name(c))
            .map_or(command, |end| &command[..end]);
        return crate::latex::is_set_up(name);
    }
    let line = match line.strip_prefix('#') {
        Some(code) if code.starts_with(|c: char| c.is_ascii_alphabetic()) => return true,
        _ => line,
    };
    let Some((word, rest)) = line.split_once(' ') else {
        return false;
    };
    let next = rest.split(' ').next().unwrap_or("");
    match word {
        "let" => rest.contains('='),
        "import" | "include" => rest.starts_with(['"', '@']),
        "set" => next.contains('('),
        "show" => next.ends_with(':') || next.contains(".where("),
        _ => false,
    }
}

/// `line`'s words, with the code in it as code: what stands between
/// backquotes, a use of a command.
fn say(line: &str, lang: Lang, words: &mut Words) {
    let mut rest = line;
    while let Some(at) = rest.find(['`', '\\', '$']) {
        words.say(&rest[..at]);
        rest = &rest[at..];
        let code = match rest.as_bytes()[0] {
            // (LaTeX's quotation marks: ``so to say''.)
            b'`' if lang != Lang::Typst => {
                let marks = rest.len() - rest.trim_start_matches('`').len();
                words.say(if marks > 1 { "“" } else { "‘" });
                rest = &rest[marks..];
                continue;
            }
            b'`' => rest[1..].find('`').map(|end| end + 2),
            b'$' => rest[1..]
                .find('$')
                .filter(|end| *end > 0)
                .map(|end| end + 2),
            _ if lang != Lang::Typst => a_use(rest),
            _ => None,
        };
        let Some(end) = code else {
            words.say(&rest[..1]);
            rest = &rest[1..];
            continue;
        };
        match rest.as_bytes()[0] {
            b'`' => words.code(&rest[1..end - 1]),
            b'$' if lang != Lang::Typst => words.put(&rest[..end]),
            b'$' => words.code(&rest[1..end - 1]),
            _ => words.code(&rest[..end]),
        }
        rest = &rest[end..];
    }
    words.say(rest);
}

/// How much of `text`, which begins with a backslash, is one use of a
/// command, with what it is given.
fn a_use(text: &str) -> Option<usize> {
    let is_name = |c: char| c.is_ascii_alphabetic() || c == '@';
    let name = text[1..].find(|c| !is_name(c)).unwrap_or(text.len() - 1);
    if name == 0 {
        return None;
    }
    let mut end = 1 + name + usize::from(text[1 + name..].starts_with('*'));
    while text[end..].starts_with(['{', '[']) {
        let mut depth = 0usize;
        let closes = text[end..].char_indices().find(|(_, c)| {
            match c {
                '{' | '[' => depth += 1,
                '}' | ']' => depth -= 1,
                _ => {}
            }
            depth == 0
        });
        let Some((at, _)) = closes else { break };
        end += at + 1;
    }
    Some(end)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(comment: &str, lang: Lang) -> Option<String> {
        let lines: Vec<&str> = comment.lines().collect();
        above(&lines, lines.len() - 1, lang)
    }

    /// What LaTeX's plain comments say: their words, each way to use the
    /// command on a line of its own, and a command in code's face.
    #[test]
    fn the_comment_above_a_command_says_what_it_is() {
        let of = |comment: &str| said(comment, Lang::Latex);
        for (comment, expected) in [
            (
                "% Define writer's name\n% Usage: \\name{<firstname>}{<lastname>}\n% Usage: \\firstname{<firstname>}",
                "Define writer's name\n\nUsage: `\\name{<firstname>}{<lastname>}`\n\nUsage: `\\firstname{<firstname>}`",
            ),
            (
                "% redefine proof-end symbol; ntheorem's \\openbox gives a hacek-C\n% after a cases environment",
                "redefine proof-end symbol; ntheorem's `\\openbox` gives a hacek-C after a cases environment",
            ),
            (
                "%%%%%%%%%%%%%%\n%%% Other meanings of \\sim %%%",
                "Other meanings of `\\sim`",
            ),
            (
                "% \\OLPbookformat{height}{width}",
                "`\\OLPbookformat{height}{width}`",
            ),
            (
                "% so ``wide'' that $x_1$ fits",
                "so “wide'' that $x_1$ fits",
            ),
            ("% 行间公式的\n% 间距", "行间公式的间距"),
        ] {
            assert_eq!(of(comment).as_deref(), Some(expected), "{comment}");
        }
    }

    /// Code put aside above a command says nothing of it, over as many lines
    /// as it has; the words over it still do.
    #[test]
    fn code_put_aside_is_no_description() {
        let latex = |comment: &str| said(comment, Lang::Latex);
        assert_eq!(latex("%\\usepackage{layout}"), None);
        assert_eq!(
            latex("% \\newcommand{\\type}{%\n%   \\mathsf{Type}\n% }\n%%%%%%"),
            None
        );
        let over = "%%% Reflexivity terms %%%\n% \\newcommand{\\reflsym}{{\\mathsf{refl}}}";
        assert_eq!(latex(over).as_deref(), Some("Reflexivity terms"));
        let typst = |comment: &str| said(comment, Lang::Typst);
        assert_eq!(typst("// #let old = 1"), None);
        assert_eq!(
            typst("// set text(size: 9pt)\n// show heading: it => it"),
            None
        );
        assert_eq!(
            typst("// show the body below it").as_deref(),
            Some("show the body below it")
        );
    }

    /// Typst's own comments are in its markup, with a line for a parameter
    /// and one for what is given back: shown as other languages' are.
    #[test]
    fn typsts_documentation_reads_as_other_languages_do() {
        let of = |comment: &str| said(comment, Lang::Typst);
        let comment = "/// Multiplies an $m times n$ matrix, *fast*.\n///\n\
            /// - mat (matrix): The matrix\n/// - angle (angle) = 0deg: By how much\n/// - ..rest: More\n/// -> array";
        assert_eq!(
            of(comment).as_deref(),
            Some(
                "Multiplies an $m\\times n$ matrix, **fast**.\n\n**Parameters**\n\n\
                 - `mat` (matrix): The matrix\n- `angle` (angle, default `0deg`): By how much\n\
                 - `..rest`: More\n\n**Returns**\n\n`array`"
            )
        );
        // Its own sections list what they list.
        let comment = "/// A star.\n/// ```example\n/// star(5)\n/// ```\n/// == Styling\n/// - radius (number): How far";
        assert_eq!(
            of(comment).as_deref(),
            Some(
                "A star.\n\n```typst\nstar(5)\n```\n\n### Styling\n\n- `radius` (number): How far"
            )
        );
        // Both kinds over one: its tools' is the one meant to be read.
        let both = "// TODO: faster\n/// The length.";
        assert_eq!(of(both).as_deref(), Some("The length."));
        assert_eq!(
            of("// ══════ Cover Page ══════").as_deref(),
            Some("Cover Page")
        );
        assert_eq!(
            of("// Map `v` from a to b_1").as_deref(),
            Some("Map `v` from a to b\\_1")
        );
    }

    /// By hand: `COMMENTS_DIR=<folder>` prints how each command and function
    /// defined in it is shown.
    #[test]
    #[ignore = "reads a folder"]
    fn comments_of_a_real_folder() {
        let Ok(dir) = std::env::var("COMMENTS_DIR") else {
            return;
        };
        let scan = crate::fs_scan::scan(dir.into());
        for file in scan.files.iter() {
            let lang = crate::highlight::detect(&file.abs);
            let Some(lang) = lang.filter(|lang| matches!(*lang, "latex" | "typst")) else {
                continue;
            };
            let Ok(source) = std::fs::read_to_string(&file.abs) else {
                continue;
            };
            for item in crate::apidoc::build_file(&source, lang) {
                if !item.doc.is_empty() {
                    println!("== {} {}\n{}\n", file.rel, item.signature, item.doc);
                }
            }
        }
    }
}
