//! How a LaTeX or a BibTeX file is drawn: which style each byte of it
//! takes, and which parts are code of another language.

use std::ops::Range;

use super::read::{self, Defines, Group, Piece, Reading};
use crate::highlight::{Lang, lang_for_fence, style_id};

/// A file's styles.
#[derive(Debug, Clone, Default)]
pub struct Shades {
    /// A style index for each byte of the file; [`PLAIN`] for none.
    pub styles: Vec<u8>,
    /// The stretches that are code of another language, in order: a
    /// listing's body.
    pub code: Vec<(Range<usize>, Lang)>,
}

/// The style of text that has none.
pub const PLAIN: u8 = u8::MAX;

impl Shades {
    fn new(source: &str) -> Shades {
        Shades {
            styles: vec![PLAIN; source.len()],
            code: Vec::new(),
        }
    }

    /// Draws `bytes` in the style named `name`.
    fn paint(&mut self, bytes: Range<usize>, name: &str) {
        let style = style_id(name).unwrap_or(PLAIN);
        if let Some(bytes) = self.styles.get_mut(bytes) {
            bytes.fill(style);
        }
    }
}

/// The commands a document is built with: they say what its parts are and
/// what it loads, and are read past the words they stand among.
const STRUCTURE: &[&str] = &[
    "begin",
    "end",
    "documentclass",
    "usepackage",
    "RequirePackage",
    "LoadClass",
    "input",
    "include",
    "includeonly",
    "subfile",
    "import",
    "subimport",
    "includegraphics",
    "bibliography",
    "bibliographystyle",
    "addbibresource",
    "printbibliography",
    "label",
    "caption",
    "item",
    "bibitem",
    "title",
    "author",
    "date",
    "maketitle",
    "tableofcontents",
    "listoffigures",
    "listoftables",
    "appendix",
    "frontmatter",
    "mainmatter",
    "backmatter",
    "footnote",
    "frametitle",
    "framesubtitle",
    "ProvidesPackage",
    "ProvidesClass",
    "NeedsTeXFormat",
    "usetheme",
    "usetikzlibrary",
    "lstinputlisting",
    "inputminted",
    "lstset",
    "hypersetup",
    "geometry",
    "graphicspath",
    "if",
    "else",
    "fi",
    "ifx",
    "ifdefined",
    "relax",
];

/// The commands whose argument is a file or a package.
const FILES: &[&str] = &[
    "documentclass",
    "usepackage",
    "RequirePackage",
    "LoadClass",
    "input",
    "include",
    "includeonly",
    "subfile",
    "includegraphics",
    "bibliography",
    "addbibresource",
    "lstinputlisting",
    "usetheme",
    "usetikzlibrary",
    "bibliographystyle",
    "graphicspath",
    "includestandalone",
    "usecolortheme",
    "usefonttheme",
    "ProvidesPackage",
    "ProvidesClass",
];

/// The commands in a formula whose argument is words.
const WORDS: &[&str] = &[
    "text",
    "textrm",
    "textbf",
    "textit",
    "textsf",
    "texttt",
    "textsc",
    "textnormal",
    "mbox",
    "hbox",
    "intertext",
    "shortintertext",
    "tag",
    "emph",
    "footnote",
];

/// How a LaTeX file is drawn.
pub fn shade(source: &str) -> Shades {
    let reading = Reading::new(source);
    let mut shades = Shades::new(source);
    let formula = in_formulas(&reading);
    for (at, token) in reading.tokens.iter().enumerate() {
        let name = match token.piece {
            Piece::Text | Piece::Blank if formula[at] => "constant",
            Piece::Text | Piece::Blank => continue,
            Piece::Comment => "comment",
            Piece::Command => command_style(reading.command(at)),
            Piece::Open | Piece::Close | Piece::BracketOpen | Piece::BracketClose => {
                "punctuation.bracket"
            }
            Piece::Math | Piece::Align => "punctuation.special",
            Piece::Parameter => "variable.parameter",
            Piece::Raw => "string",
        };
        shades.paint(token.start..token.end, name);
    }
    for at in 0..reading.tokens.len() {
        if reading.tokens[at].piece == Piece::Command {
            arguments(&reading, at, &mut shades);
        }
    }
    for definition in &reading.definitions {
        let name = match definition.defines {
            Defines::Command | Defines::Alias => "function.definition",
            Defines::Environment | Defines::Theorem => "type",
        };
        shades.paint(definition.name.clone(), name);
    }
    listings(&reading, &mut shades);
    shades
}

/// Which tokens are in a formula: not the words of a `\text` in one.
fn in_formulas(reading: &Reading) -> Vec<bool> {
    let count = reading.tokens.len();
    let mut change = vec![0i32; count + 1];
    let mut span = |range: Range<usize>, by: i32| {
        if range.start < range.end && range.end <= count {
            change[range.start] += by;
            change[range.end] -= by;
        }
    };
    for formula in &reading.formulas {
        span(formula.open + 1..formula.close, 1);
    }
    for environment in &reading.environments {
        if read::is_math(reading.name(environment)) {
            span(environment.body..environment.end, 1);
        }
    }
    let mut depth = 0;
    let mut out = vec![false; count];
    // The words in a formula, by where their group ends.
    let mut words: Vec<(usize, i32)> = Vec::new();
    for at in 0..count {
        depth += change[at];
        while words.last().is_some_and(|&(end, _)| end <= at) {
            words.pop();
        }
        let around = words.last().map_or(0, |&(_, depth)| depth);
        out[at] = depth > around;
        if out[at]
            && WORDS.contains(&reading.command(at))
            && let Some(group) = reading.arguments(at).group()
        {
            words.push((group.close, depth));
        }
    }
    out
}

fn command_style(name: &str) -> &'static str {
    let one_sign = name.len() == 1 && !name.chars().all(char::is_alphabetic);
    if STRUCTURE.contains(&name)
        || read::section_level(name).is_some()
        || super::outline::refers(name)
        || super::outline::cites(name)
        || read::defines(name)
    {
        return "keyword";
    }
    match name {
        "\\" => "punctuation.special",
        "" => "punctuation",
        // `\%`, `\{`, `\,`: a sign written as it is.
        _ if one_sign => "escape",
        _ => "function",
    }
}

/// What the command at `at` takes: a title, a label, a file, its options.
fn arguments(reading: &Reading, at: usize, shades: &mut Shades) {
    let name = reading.command(at);
    let mut arguments = reading.arguments(at);
    if arguments.star() {
        shades.paint(reading.span(&(arguments.at - 1..arguments.at)), "keyword");
    }
    let mut first = arguments;
    while let Some(option) = first.option() {
        options(reading, option, shades);
    }
    if matches!(name, "begin" | "end") {
        if let Some(group) = arguments.short() {
            shades.paint(reading.bytes(group), "type");
            while let Some(option) = arguments.option() {
                options(reading, option, shades);
            }
        }
    } else if read::section_level(name).is_some() || matches!(name, "title" | "frametitle") {
        if let Some(title) = first.short() {
            words(reading, title, "function.definition", shades);
        }
    } else if super::outline::refers(name)
        || super::outline::cites(name)
        || super::outline::is_label(name)
        || name == "bibitem"
    {
        while let Some(keys) = first.short() {
            words(reading, keys, "label", shades);
            while first.option().is_some() {}
            if !(name.ends_with("cites") || name.ends_with("range")) {
                break;
            }
        }
    } else if FILES.contains(&name) {
        if let Some(file) = first.short() {
            words(reading, file, "string", shades);
        }
    } else if matches!(
        name,
        "lstset" | "hypersetup" | "geometry" | "setminted" | "tikzset" | "pgfplotsset"
    ) && let Some(settings) = first.group()
    {
        options(reading, settings, shades);
    }
}

/// Draws the words of `group`, its commands and signs aside.
fn words(reading: &Reading, group: Group, style: &str, shades: &mut Shades) {
    for token in &reading.tokens[group.open + 1..group.close] {
        if token.piece == Piece::Text {
            shades.paint(token.start..token.end, style);
        }
    }
}

/// Draws the names of the options in `group`: `width` of `[width=3cm]`.
fn options(reading: &Reading, group: Group, shades: &mut Shades) {
    let mut depth = 0usize;
    // Whether what comes next is an option's name.
    let mut named = true;
    for token in &reading.tokens[group.open + 1..group.close] {
        match token.piece {
            Piece::Open | Piece::BracketOpen => depth += 1,
            Piece::Close | Piece::BracketClose => depth = depth.saturating_sub(1),
            Piece::Text if depth == 0 => {
                let text = &reading.source[token.start..token.end];
                let mut at = token.start;
                for part in text.split_inclusive(',') {
                    let name = part.split(['=', ',']).next().unwrap_or("");
                    let start = at + (name.len() - name.trim_start().len());
                    let known = name.trim();
                    if named && part.contains('=') && !known.is_empty() {
                        shades.paint(start..start + known.len(), "property");
                    }
                    at += part.len();
                    named = part.ends_with(',');
                }
            }
            _ => {}
        }
    }
}

/// Where the listings of a file are whose language is known, and which it
/// is.
pub(super) fn code_in(reading: &Reading) -> Vec<(Range<usize>, Lang)> {
    let mut shades = Shades::default();
    listings(reading, &mut shades);
    shades.code
}

/// The bodies of listings whose language is known, drawn as that language.
fn listings(reading: &Reading, shades: &mut Shades) {
    // What `\lstset{language=…}` said last.
    let mut usual: Option<Lang> = None;
    for at in 0..reading.tokens.len() {
        match reading.command(at) {
            "lstset" => {
                if let Some(settings) = reading.arguments(at).group()
                    && let Some(language) = read::option_value(reading, settings, &["language"])
                {
                    usual = listing_language(&reading.source[language]);
                }
            }
            "begin" => {
                let mut arguments = reading.arguments(at);
                let Some(group) = arguments.short() else {
                    continue;
                };
                let name = reading.inside(group).trim();
                let option = arguments.option();
                let language = match name {
                    "minted" => arguments
                        .short()
                        .and_then(|g| listing_language(reading.inside(g))),
                    "lstlisting" => option
                        .and_then(|g| read::option_value(reading, g, &["language"]))
                        .map_or(usual, |value| listing_language(&reading.source[value])),
                    "luacode" | "luacode*" => Some(Lang::Lua),
                    "pycode" | "pyconsole" | "sageblock" | "sagesilent" => Some(Lang::Python),
                    // What `\newminted{python}` makes.
                    _ => name
                        .strip_suffix("code")
                        .filter(|language| !language.is_empty())
                        .and_then(listing_language),
                };
                let body = reading.tokens.get(arguments.at);
                if let (Some(language), Some(body)) = (language, body)
                    && body.piece == Piece::Raw
                    && !matches!(language, Lang::Latex | Lang::Bibtex)
                {
                    shades.code.push((body.start..body.end, language));
                }
            }
            _ => {}
        }
    }
}

/// The language `\begin{minted}` or `language=` names: `Python`,
/// `[LaTeX]TeX`.
fn listing_language(name: &str) -> Option<Lang> {
    let name = name.rsplit(']').next().unwrap_or(name).trim();
    Lang::from_key(lang_for_fence(name.trim_matches(['{', '}']))?)
}

/// How a BibTeX file is drawn.
pub fn shade_bibliography(source: &str) -> Shades {
    let mut shades = Shades::new(source);
    // What stands outside every `@…{…}` is a comment.
    let mut at = 0;
    for record in super::bib::records(source) {
        shades.paint(at..record.start, "comment");
        at = record.end;
        shades.paint(record.start..record.of.end, "keyword");
        if source[record.of.clone()].eq_ignore_ascii_case("comment") {
            shades.paint(record.start..record.end, "comment");
            continue;
        }
        shades.paint(record.key.clone(), "function.definition");
        for (name, value) in &record.fields {
            shades.paint(name.clone(), "property");
            let text = &source[value.clone()];
            let style = match text.bytes().next() {
                Some(b'{' | b'"') => "string",
                Some(b'0'..=b'9') => "number",
                _ => "constant",
            };
            shades.paint(value.clone(), style);
        }
    }
    shades.paint(at..source.len(), "comment");
    shades
}
