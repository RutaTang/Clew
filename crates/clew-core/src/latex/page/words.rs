//! What stands in a line of a LaTeX page: words and how they are set,
//! formulas, references, citations, notes.

use super::*;
use crate::latex::expand::join;
use crate::latex::outline::{cites, listed, refers};
use crate::latex::plain::{self, accented, after_name, part_of_work, typed, unsaid};
use crate::latex::symbols;
use crate::passages::page::{kind_word, own_words, trimmed};

/// How the words of a run are set by what is round them.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Style {
    bold: bool,
    italic: bool,
    /// How many groups it is in.
    deep: usize,
}

/// How deep a run's groups are followed.
const DEEPEST: usize = 60;

/// What follows a command read.
enum Next {
    /// The token the run goes on at.
    At(usize),
    /// The rest of the run, set another way: `\bfseries`.
    Rest(&'static str, Style),
}

impl Writer<'_> {
    /// The tokens `range` as words of a line, in Markdown.
    pub(super) fn words(&mut self, f: &File, range: Range<usize>) -> String {
        let mut out = Words::default();
        self.run(f, range, Style::default(), &mut out);
        out.text
    }

    fn run(&mut self, f: &File, range: Range<usize>, style: Style, out: &mut Words) {
        if style.deep > DEEPEST {
            return;
        }
        let r = &f.r;
        let deeper = Style {
            deep: style.deep + 1,
            ..style
        };
        let mut at = range.start;
        while at < range.end.min(r.tokens.len()) {
            let mut next = at + 1;
            match r.tokens[at].piece {
                Piece::Comment | Piece::Close | Piece::Parameter => {}
                Piece::Blank | Piece::Align => out.space(),
                Piece::Math => {
                    if let Some(&close) = f.formulas.get(&at).filter(|&&c| c < range.end) {
                        let tex = self.tex(f, at + 1..close);
                        match proofs::drawn(&tex) {
                            Some(by) => out.styled("*", by),
                            None => out.put(&self.page.formula(&tex, true)),
                        }
                        next = close + 1;
                    }
                }
                Piece::BracketOpen => out.say("["),
                Piece::BracketClose => out.say("]"),
                Piece::Raw => out.code(r.text(at)),
                Piece::Text => {
                    let text = typed(r.text(at)).replace('`', "‘").replace('\'', "’");
                    out.say(&text);
                }
                Piece::Open => {
                    if let Some(close) = r.pair(at).filter(|&c| c > at && c < range.end) {
                        self.run(f, at + 1..close, deeper, out);
                        next = close + 1;
                    }
                }
                Piece::Command => match self.command(f, at, range.end, deeper, out) {
                    Next::At(after) => next = after,
                    Next::Rest(mark, style) => {
                        let mut rest = Words::default();
                        self.run(f, at + 1..range.end, style, &mut rest);
                        return out.styled(mark, &rest.text);
                    }
                },
            }
            at = next.max(at + 1);
        }
    }

    /// `group` between two of `mark`, where it is not set so already.
    fn styled(&mut self, f: &File, group: Group, mark: &str, style: Style, out: &mut Words) {
        let already = match mark {
            "**" => style.bold,
            "*" => style.italic,
            _ => false,
        };
        let style = Style {
            bold: style.bold || mark == "**",
            italic: style.italic || mark == "*",
            ..style
        };
        let mut words = Words::default();
        self.run(f, inside(group), style, &mut words);
        match already {
            true => out.put(&words.text),
            false => out.styled(mark, &words.text),
        }
    }

    fn command(&mut self, f: &File, at: usize, end: usize, style: Style, out: &mut Words) -> Next {
        let r = &f.r;
        let name = r.command(at);
        let mut arguments = r.arguments(at);
        arguments.star();
        let given = |group: Option<Group>| group.filter(|g| g.close < end);
        if is_label(name) {
            arguments.short();
            return Next::At(arguments.at);
        }
        if refers(name) && name != "hyperref" {
            return Next::At(self.referred(f, at, end, out));
        }
        if cites(name) {
            return Next::At(self.cited(f, at, end, style, out));
        }
        if proofs::begins(name)
            && let Some((tex, after)) = self.derivation(f, at, end)
        {
            out.put(&self.page.formula(&tex, true));
            return Next::At(after);
        }
        match name {
            "\\" | "newline" | "linebreak" | "tabularnewline" => {
                arguments.option();
                out.line_break();
                return Next::At(arguments.at.max(at + 1));
            }
            "and" | "And" | "AND" => {
                let long = out.text.trim_end().len();
                out.text.truncate(long);
                out.put(", ");
                return Next::At(at + 1);
            }
            "item" => {
                if !out.text.is_empty() {
                    out.line_break();
                }
                out.put("• ");
                return Next::At(arguments.at);
            }
            "bfseries" | "bf" if !style.bold => {
                return Next::Rest(
                    "**",
                    Style {
                        bold: true,
                        ..style
                    },
                );
            }
            "itshape" | "it" | "em" | "slshape" | "sl" if !style.italic => {
                let style = Style {
                    italic: true,
                    ..style
                };
                return Next::Rest("*", style);
            }
            "textbf" | "textbfit" => {
                if let Some(group) = given(arguments.group()) {
                    self.styled(f, group, "**", style, out);
                    return Next::At(group.close + 1);
                }
            }
            "emph" | "textit" | "textsl" => {
                if let Some(group) = given(arguments.group()) {
                    self.styled(f, group, "*", style, out);
                    return Next::At(group.close + 1);
                }
            }
            "sout" | "st" => {
                if let Some(group) = given(arguments.group()) {
                    self.styled(f, group, "~~", style, out);
                    return Next::At(group.close + 1);
                }
            }
            "texttt" | "code" | "lstinline" | "verb" | "mintinline" | "Verb" | "path"
            | "nolinkurl" => {
                while arguments.option().is_some() {}
                // As it is written, between the signs it is in.
                for raw in [arguments.at, arguments.at + 1, arguments.at + 3] {
                    if raw < end && r.tokens[raw].piece == Piece::Raw {
                        let text = r.text(raw);
                        let own = r.tokens[raw - 1].piece == Piece::Open;
                        let mut inner = text.chars();
                        if !own && text.chars().count() > 1 {
                            inner.next();
                            inner.next_back();
                        }
                        out.code(inner.as_str());
                        return Next::At(raw + 1 + usize::from(own));
                    }
                }
                if let Some(group) = given(arguments.group()) {
                    let words = inside(group).all(|t| {
                        !matches!(r.tokens[t].piece, Piece::Math | Piece::Raw)
                            && !refers(r.command(t))
                            && !cites(r.command(t))
                    });
                    match words {
                        true => out.code(&plain::plain(r, inside(group))),
                        false => self.run(f, inside(group), style, out),
                    }
                    return Next::At(group.close + 1);
                }
            }
            "url" => {
                if let Some(group) = given(arguments.group()) {
                    let url = r.inside(group).trim();
                    out.link(&said(url), url);
                    return Next::At(group.close + 1);
                }
            }
            "href" => {
                while arguments.option().is_some() {}
                if let (Some(url), Some(text)) =
                    (given(arguments.group()), given(arguments.group()))
                {
                    let words = self.words(f, inside(text));
                    out.link(&words, &r.inside(url).trim().replace("\\", ""));
                    return Next::At(text.close + 1);
                }
            }
            "hyperref" => {
                let label = arguments.option().map(|g| r.inside(g).trim());
                if let Some(text) = given(arguments.group()) {
                    let words = self.words(f, inside(text));
                    match label.and_then(|label| self.around.label(label)) {
                        Some(leads) => out.link(&words, &leads.url),
                        None => out.put(&words),
                    }
                    return Next::At(text.close + 1);
                }
            }
            "includegraphics" | "includesvg" | "adjincludegraphics" | "epsfig" => {
                while arguments.option().is_some() {}
                if let Some(group) = given(arguments.group()) {
                    let name = r.inside(group).trim().trim_matches(['"', '{', '}']);
                    if let Some(url) = self.around.picture(name, self.from.as_deref()) {
                        out.put(&format!("![](<{url}>)"));
                    }
                    return Next::At(group.close + 1);
                }
            }
            "footnote" | "footnotetext" | "marginpar" | "marginnote" | "sidenote" | "thanks" => {
                arguments.option();
                if let Some(group) = given(arguments.group()) {
                    if self.much == Much::All {
                        let note = self.words(f, inside(group));
                        out.put(&self.notes.keep(&note));
                    }
                    return Next::At(group.close + 1);
                }
            }
            "ensuremath" => {
                if let Some(group) = given(arguments.group()) {
                    let tex = self.tex(f, inside(group));
                    let formula = self.page.formula(&tex, true);
                    out.put(&formula);
                    return Next::At(group.close + 1);
                }
            }
            "texorpdfstring" => {
                if let (Some(typeset), Some(plain)) =
                    (given(arguments.group()), given(arguments.group()))
                {
                    self.run(f, inside(typeset), style, out);
                    return Next::At(plain.close + 1);
                }
            }
            "textsuperscript" | "textsubscript" | "tnote" => {
                if let Some(group) = given(arguments.group()) {
                    let moved = match name {
                        "textsubscript" => symbols::lowered,
                        _ => symbols::raised,
                    };
                    let text = plain::plain(r, inside(group));
                    match text.chars().map(moved).collect::<Option<String>>() {
                        Some(small) => out.put(&small),
                        None => self.run(f, inside(group), style, out),
                    }
                    return Next::At(group.close + 1);
                }
            }
            "enquote" | "say" | "textquote" => {
                arguments.option();
                if let Some(group) = given(arguments.group()) {
                    out.put("“");
                    self.run(f, inside(group), style, out);
                    out.put("”");
                    return Next::At(group.close + 1);
                }
            }
            "SI" | "si" | "qty" | "unit" | "num" | "SIrange" | "qtyrange" | "numrange" | "ang" => {
                if let Some((text, after)) = measured(r, at, end) {
                    out.say(&text);
                    return Next::At(after);
                }
            }
            "begin" => {
                if let Some(e) = f.begun(at).filter(|e| e.after <= end) {
                    if read::is_math(r.name(e)) {
                        let tex = self.formula_tex(f, e.begin..e.after);
                        let formula = self.page.formula(&tex, true);
                        out.put(&formula);
                        return Next::At(e.after);
                    }
                    let mut given = r.arguments(e.body.saturating_sub(1));
                    while given.option().is_some() {}
                    if r.name(e).starts_with("tabular") || r.name(e) == "minipage" {
                        given.short();
                    }
                    return Next::At(given.at);
                }
            }
            "'" | "`" | "^" | "\"" | "~" | "=" | "." | "c" | "v" | "u" | "H" | "k" | "r" => {
                if let Some((letter, after)) = accented(r, at, end, name) {
                    out.say(&letter);
                    return Next::At(after);
                }
                return Next::At(at + 1);
            }
            _ => {}
        }
        if let Some((sign, after)) = plain::by_number(r, at, end) {
            out.say(&sign);
            return Next::At(after);
        }
        if let Some(sign) = symbols::sign(name) {
            out.say(sign);
            return Next::At(after_name(r, at));
        }
        if let Some(groups) = left_out(name) {
            return Next::At(given_groups(r, at, groups).min(end));
        }
        if let Some(groups) = unsaid(name) {
            return Next::At(given_groups(r, at, groups).min(end));
        }
        // How it is boxed, and then what is in the box.
        while arguments.option().is_some() {}
        for _ in 0..boxed(name).unwrap_or(0) {
            if given(arguments.group()).is_none() {
                return Next::At(at + 1);
            }
            while arguments.option().is_some() {}
        }
        // Any other says what it is given, its parts apart.
        let mut after = arguments.at;
        let mut first = true;
        while after < end
            && r.tokens[after].piece == Piece::Open
            && let Some(close) = r.pair(after).filter(|&c| c < end)
        {
            let group = Group { open: after, close };
            after = close + 1;
            if is_setting(r.inside(group)) {
                continue;
            }
            if !first {
                out.space();
            }
            first = false;
            self.run(f, inside(group), style, out);
        }
        Next::At(after.min(end))
    }

    /// What a reference leads to, in its words; the token after it.
    fn referred(&mut self, f: &File, at: usize, end: usize, out: &mut Words) -> usize {
        let r = &f.r;
        let name = r.command(at);
        let Some((labels, after)) = labels(r, at, end) else {
            return at + 1;
        };
        let brackets = matches!(name, "eqref" | "subeqref" | "labelcref");
        let between = if name.ends_with("range") { "–" } else { ", " };
        let kind = matches!(
            name.to_ascii_lowercase().as_str(),
            "autoref" | "cref" | "vref" | "zcref" | "crefrange"
        );
        let language = self.commands.language();
        let made = |name: &str| {
            let title = self.commands.title(name).map(str::to_string);
            title.or_else(|| statement_word(name).filter(|_| language == "en"))
        };
        if brackets {
            out.say("(");
        }
        for (i, label) in labels.iter().enumerate() {
            if i > 0 {
                out.put(between);
            }
            let leads = self.around.label(label);
            if i == 0
                && kind
                && let Some(word) = kind_word(label, leads.as_ref(), language, made)
            {
                let word = match name.starts_with('c') || name.starts_with('v') {
                    true => word.to_lowercase(),
                    false => word,
                };
                out.say(&word);
                out.put(" ");
            }
            match leads {
                Some(leads) => out.leads(&leads),
                None => out.say(&own_words(label)),
            }
        }
        if brackets {
            out.say(")");
        }
        after
    }

    /// The works cited, by author and year; the token after the citation.
    fn cited(&mut self, f: &File, at: usize, end: usize, style: Style, out: &mut Words) -> usize {
        let r = &f.r;
        let name = r.command(at);
        let bare = name.to_ascii_lowercase();
        let mut arguments = r.arguments(at);
        arguments.star();
        let mut after = at + 1;
        let mut words = Words::default();
        loop {
            let (first, second) = (arguments.option(), arguments.option());
            let Some(keys) = arguments.short().filter(|g| g.close < end) else {
                break;
            };
            after = keys.close + 1;
            // One note is the one after; of two, the first is before.
            let (before, behind) = match second {
                Some(_) => (first, second),
                None => (None, first),
            };
            if !words.text.is_empty() {
                words.put("; ");
            }
            if let Some(before) = before {
                self.run(f, inside(before), style, &mut words);
                words.space();
            }
            for (i, key) in listed(r, keys).into_iter().enumerate() {
                let key = &r.source[key];
                if key == "*" {
                    for key in self.around.works() {
                        self.cited.keep(&key);
                    }
                    continue;
                }
                if key.is_empty() {
                    continue;
                }
                self.cited.keep(key);
                if i > 0 {
                    words.put("; ");
                }
                match self.around.work(key) {
                    Some(mut work) => {
                        work.words = part_of_work(&bare, work.words);
                        words.leads(&work);
                    }
                    None => words.say(key),
                }
            }
            if let Some(behind) = behind.filter(|g| !r.inside(*g).trim().is_empty()) {
                words.put(", ");
                self.run(f, inside(behind), style, &mut words);
            }
            if !name.ends_with("cites") {
                break;
            }
        }
        if bare == "nocite" || words.text.is_empty() {
            return after;
        }
        let in_text = [
            "citet",
            "citea",
            "citey",
            "citetitle",
            "textcite",
            "citealt",
            "citealp",
        ]
        .iter()
        .any(|start| bare.starts_with(start));
        match in_text {
            true => out.put(&words.text),
            false => {
                out.say("[");
                out.put(&words.text);
                out.say("]");
            }
        }
        after
    }

    /// The formula of the tokens `range`, on its own.
    pub(super) fn formula(&mut self, f: &File, range: Range<usize>) -> Vec<Block> {
        if let Some(blocks) = self.formulas_and_words(f, range.start) {
            return blocks;
        }
        let tex = self.formula_tex(f, range);
        self.long += tex.chars().count() / 2;
        let letter = match proofs::drawn(&tex) {
            Some(by) => {
                let mut words = Words::default();
                words.styled("*", by);
                return centred(Block::words(&words.text).into_iter().collect());
            }
            None => self.page.formula(&tex, false),
        };
        match letter.is_empty() {
            true => Vec::new(),
            false => vec![Block::other(letter)],
        }
    }

    /// The lines of a formula with words between them (`\intertext`): the
    /// words are as any others here, and what stands between them a formula
    /// each.
    fn formulas_and_words(&mut self, f: &File, begin: usize) -> Option<Vec<Block>> {
        let r = &f.r;
        let e = f.begun(begin)?;
        let name = r.name(e);
        let lines = name.trim_end_matches('*');
        let words = |t: &usize| matches!(r.command(*t), "intertext" | "shortintertext");
        if !matches!(lines, "align" | "gather" | "flalign" | "eqnarray")
            || !(e.body..e.end).any(|t| words(&t))
        {
            return None;
        }
        let mut out = Vec::new();
        let mut from = e.body;
        loop {
            let next = (from..e.end).find(words);
            let tex = self.tex(f, from..next.unwrap_or(e.end));
            let tex = trimmed(&tex);
            let tex = tex.strip_suffix("\\\\").unwrap_or(tex);
            if !tex.trim().is_empty() {
                let tex = format!("\\begin{{{name}}}{tex}\\end{{{name}}}");
                self.long += tex.chars().count() / 2;
                out.push(Block::other(self.page.formula(&tex, false)));
            }
            let Some(next) = next else {
                return Some(out);
            };
            let group = r.arguments(next).group().filter(|g| g.close < e.end)?;
            let words = self.words(f, inside(group));
            self.long += words.chars().count();
            out.extend(Block::words(&words));
            from = group.close + 1;
        }
    }

    /// The TeX of a formula, its environment one a typesetter knows.
    fn formula_tex(&mut self, f: &File, range: Range<usize>) -> String {
        let r = &f.r;
        let Some(e) = f.begun(range.start) else {
            return self.tex(f, range);
        };
        let name = r.name(e);
        let bare = name.trim_end_matches('*');
        let mut given = r.arguments(e.body.saturating_sub(1));
        match bare {
            "displaymath" | "math" | "dmath" | "dgroup" => self.tex(f, e.body..e.end),
            "empheq" => {
                given.option();
                let of = given.short().map_or("align*", |g| r.inside(g).trim());
                let inner = self.tex(f, given.at..e.end);
                format!("\\begin{{{of}}}{inner}\\end{{{of}}}")
            }
            "IEEEeqnarray" | "IEEEeqnarraybox" | "darray" => {
                given.option();
                let columns = given.short().map_or("rcl", |g| r.inside(g));
                let columns: String = columns
                    .to_lowercase()
                    .chars()
                    .filter(|c| "lcr".contains(*c))
                    .collect();
                let inner = self.tex(f, given.at..e.end);
                format!("\\begin{{darray}}{{{columns}}}{inner}\\end{{darray}}")
            }
            "xalignat" => {
                let inner = self.tex(f, e.body..e.end);
                format!("\\begin{{alignat*}}{inner}\\end{{alignat*}}")
            }
            "mathpar" | "mathparpagebreakable" => {
                let inner = self.tex(f, e.body..e.end);
                format!("\\begin{{gather*}}{inner}\\end{{gather*}}")
            }
            _ => self.tex(f, range),
        }
    }

    /// The tokens `range` of a formula, as TeX that says nothing of the
    /// document round it: its labels left out, its references in words.
    pub(super) fn tex(&mut self, f: &File, range: Range<usize>) -> String {
        let r = &f.r;
        let mut out = String::new();
        let mut at = range.start;
        while at < range.end {
            let mut next = at + 1;
            match r.tokens[at].piece {
                Piece::Comment => {}
                Piece::Blank => out.push(' '),
                Piece::Command => {
                    let name = r.command(at);
                    let mut arguments = r.arguments(at);
                    arguments.star();
                    if is_label(name) || name == "index" {
                        arguments.short();
                        next = arguments.at;
                    } else if refers(name) {
                        if let Some((labels, after)) = labels(r, at, range.end) {
                            let mut words: Vec<String> = Vec::new();
                            for label in &labels {
                                let leads = self.around.label(label);
                                words.push(leads.map_or_else(|| own_words(label), |l| l.words));
                            }
                            let words = lettered(&words.join(", "));
                            out.push_str(&match name {
                                "eqref" => format!("\\text{{({words})}}"),
                                _ => format!("\\text{{{words}}}"),
                            });
                            next = after;
                        }
                    } else if cites(name) {
                        while arguments.option().is_some() {}
                        arguments.short();
                        next = arguments.at;
                    } else if matches!(
                        name,
                        "xspace"
                            | "IEEEyesnumber"
                            | "IEEEnonumber"
                            | "IEEEeqnarraynumspace"
                            | "IEEEyessubnumber"
                            | "IEEEnosubnumber"
                            | "qedhere"
                            | "qed"
                            | "displaybreak"
                            | "allowdisplaybreaks"
                    ) {
                        arguments.option();
                        next = arguments.at;
                    } else if matches!(
                        name,
                        "SI" | "si"
                            | "qty"
                            | "unit"
                            | "num"
                            | "ang"
                            | "numrange"
                            | "SIrange"
                            | "qtyrange"
                    ) && let Some((text, after)) = measured(r, at, range.end)
                    {
                        out.push_str(&measure_tex(&text));
                        next = after;
                    } else if proofs::begins(name)
                        && let Some((tex, after)) = self.derivation(f, at, range.end)
                    {
                        out.push_str(&tex);
                        next = after;
                    } else if matches!(name, "inferrule" | "infer" | "deduce")
                        && let Some((tex, after)) = self.rule(f, at, range.end)
                    {
                        out.push_str(&tex);
                        next = after;
                    } else if name == "IEEEeqnarraymulticol" {
                        out.push_str("\\multicolumn ");
                    } else if name == "and" {
                        out.push_str("\\qquad ");
                    } else if matches!(name, "footnotemark" | "footnotetext" | "footnote") {
                        arguments.option();
                        arguments.group();
                        next = arguments.at;
                    } else if matches!(name, "hbox" | "vbox" | "vtop")
                        && (r.text(at + 1).trim_start().starts_with("to")
                            || r.text(at + 1).trim_start().starts_with("spread"))
                    {
                        // How wide the box is.
                        out.push_str("\\hbox ");
                        next = at + 2;
                    } else if name == "tikz"
                        && let Some((rest, after)) = proofs::pointer(r, at, range.end)
                    {
                        join(&mut out, rest);
                        next = after;
                    } else if matches!(name, "intertext" | "shortintertext")
                        && let Some(group) = arguments.group().filter(|g| g.close < range.end)
                    {
                        let words = self.tex(f, inside(group));
                        out.push_str(&format!("\\text{{{words}}}\\\\ "));
                        next = group.close + 1;
                    } else {
                        join(&mut out, r.text(at));
                    }
                }
                _ => join(&mut out, r.text(at)),
            }
            at = next.max(at + 1);
        }
        out
    }
}

/// Whether what a command is given says how something is set rather than
/// anything of the text: a length, `key=value`.
fn is_setting(text: &str) -> bool {
    let text = text.trim();
    let key = text.split_once('=').is_some_and(|(key, value)| {
        !key.is_empty()
            && !value.starts_with('=')
            && key
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '/' | '.' | '_'))
    });
    let number = text.trim_start_matches(|c: char| c.is_ascii_digit() || "-+.".contains(c));
    let length = number.len() < text.len()
        && (matches!(
            number.trim(),
            "pt" | "em" | "ex" | "cm" | "mm" | "in" | "pc" | "bp"
        ) || (number.trim().starts_with('\\')
            && ["width", "height", "skip", "sep", "size"]
                .iter()
                .any(|end| number.trim().ends_with(end))));
    key || length
}

/// The labels the reference at `at` names, and the token after it.
fn labels(r: &Reading, at: usize, end: usize) -> Option<(Vec<String>, usize)> {
    let mut arguments = r.arguments(at);
    arguments.star();
    while arguments.option().is_some() {}
    let mut labels = Vec::new();
    let groups = if r.command(at).ends_with("range") {
        2
    } else {
        1
    };
    for _ in 0..groups {
        let group = arguments.short().filter(|g| g.close < end)?;
        labels.extend(
            listed(r, group)
                .into_iter()
                .map(|label| r.source[label].to_string())
                .filter(|label| !label.is_empty()),
        );
    }
    (!labels.is_empty()).then_some((labels, arguments.at))
}

/// `text` in a formula's `\text`: its signs that are TeX's left out.
fn lettered(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\\' | '{' | '}' | '$' | '&' | '#' | '^' | '_' | '%' | '~' => ' ',
            c => c,
        })
        .collect()
}

/// The units `siunitx` names, and what comes before them.
const UNITS: &[(&str, &str)] = &[
    ("ampere", "A"),
    ("angstrom", "Å"),
    ("bar", "bar"),
    ("becquerel", "Bq"),
    ("bit", "bit"),
    ("byte", "B"),
    ("candela", "cd"),
    ("celsius", "°C"),
    ("centi", "c"),
    ("coulomb", "C"),
    ("cubed", "³"),
    ("dalton", "Da"),
    ("day", "d"),
    ("deci", "d"),
    ("decibel", "dB"),
    ("degree", "°"),
    ("degreeCelsius", "°C"),
    ("electronvolt", "eV"),
    ("farad", "F"),
    ("femto", "f"),
    ("gibi", "Gi"),
    ("giga", "G"),
    ("gram", "g"),
    ("gray", "Gy"),
    ("henry", "H"),
    ("hertz", "Hz"),
    ("hour", "h"),
    ("joule", "J"),
    ("kelvin", "K"),
    ("kibi", "Ki"),
    ("kilo", "k"),
    ("kilogram", "kg"),
    ("liter", "L"),
    ("litre", "L"),
    ("lumen", "lm"),
    ("lux", "lx"),
    ("mebi", "Mi"),
    ("mega", "M"),
    ("meter", "m"),
    ("metre", "m"),
    ("micro", "µ"),
    ("milli", "m"),
    ("minute", "min"),
    ("mole", "mol"),
    ("nano", "n"),
    ("newton", "N"),
    ("ohm", "Ω"),
    ("pascal", "Pa"),
    ("per", "/"),
    ("percent", "%"),
    ("peta", "P"),
    ("pico", "p"),
    ("radian", "rad"),
    ("second", "s"),
    ("siemens", "S"),
    ("sievert", "Sv"),
    ("squared", "²"),
    ("tebi", "Ti"),
    ("tera", "T"),
    ("tesla", "T"),
    ("tonne", "t"),
    ("volt", "V"),
    ("watt", "W"),
    ("weber", "Wb"),
];

/// `\SI{5}{\kilo\metre}` as `5 km`, and the token after it.
fn measured(r: &Reading, at: usize, end: usize) -> Option<(String, usize)> {
    let name = r.command(at);
    let mut arguments = r.arguments(at);
    arguments.star();
    arguments.option();
    let mut group = || {
        let group = arguments.short().filter(|g| g.close < end);
        while group.is_some() && arguments.option().is_some() {}
        group
    };
    let number = |group: Group| {
        let text = r.inside(group).trim().replace("+-", "±").replace('-', "−");
        match text.split_once(['e', 'E']) {
            Some((digits, power)) => {
                let power: String = power
                    .trim_start_matches('+')
                    .chars()
                    .map(|c| if c == '−' { '-' } else { c })
                    .filter_map(symbols::raised)
                    .collect();
                format!("{digits} × 10{power}")
            }
            None => text,
        }
    };
    let unit = |group: Group| {
        let mut out = String::new();
        for t in inside(group) {
            match r.tokens[t].piece {
                Piece::Command => {
                    let name = r.command(t);
                    match UNITS.binary_search_by(|(n, _)| (*n).cmp(name)) {
                        Ok(known) => out.push_str(UNITS[known].1),
                        // The short ones say themselves: `\km`, `\us`.
                        Err(_) => match name.strip_prefix('u') {
                            Some(of) if !of.is_empty() && of.len() < 4 => {
                                out.push('µ');
                                out.push_str(of);
                            }
                            _ => out.push_str(name),
                        },
                    }
                }
                Piece::Text => {
                    out.push_str(&r.text(t).trim().replace('.', "·").replace('~', " "));
                }
                _ => {}
            }
        }
        // `s^{-1}`, its braces gone already.
        let mut powers = String::new();
        let mut raised = false;
        for c in out.chars() {
            raised = c == '^' || (raised && (c == '-' || c.is_ascii_digit()));
            match (raised, c) {
                (true, '^') => {}
                (true, c) => powers.extend(symbols::raised(c)),
                (false, c) => powers.push(c),
            }
        }
        powers
    };
    let joined = |value: String, unit: String| match unit.as_str() {
        "%" | "°" => format!("{value}{unit}"),
        _ => format!("{value} {unit}"),
    };
    let text = match name {
        "num" => number(group()?),
        "ang" => format!("{}°", r.inside(group()?).replace(';', " ").trim()),
        "si" | "unit" => unit(group()?),
        "SI" | "qty" => {
            let value = number(group()?);
            joined(value, unit(group()?))
        }
        "numrange" => format!("{} to {}", number(group()?), number(group()?)),
        _ => {
            let value = format!("{} to {}", number(group()?), number(group()?));
            joined(value, unit(group()?))
        }
    };
    Some((text, arguments.at))
}

/// A measure in a formula.
fn measure_tex(text: &str) -> String {
    const RAISED: &str = "⁰¹²³⁴⁵⁶⁷⁸⁹⁻";
    let mut out = String::new();
    let mut letters = String::new();
    let mut raised = String::new();
    let done = |letters: &mut String, out: &mut String| {
        if !letters.is_empty() {
            out.push_str(&format!("\\mathrm{{{letters}}}"));
            letters.clear();
        }
    };
    for c in text.chars().chain(['\0']) {
        if let Some(digit) = RAISED.chars().position(|r| r == c) {
            done(&mut letters, &mut out);
            raised.extend("0123456789-".chars().nth(digit));
            continue;
        }
        if !raised.is_empty() {
            out.push_str(&format!("^{{{raised}}}"));
            raised.clear();
        }
        if c.is_ascii_alphabetic() {
            letters.push(c);
            continue;
        }
        done(&mut letters, &mut out);
        match c {
            '\0' => {}
            ' ' => out.push_str("\\,"),
            '×' => out.push_str("\\times "),
            '°' => out.push_str("^{\\circ}"),
            'µ' => out.push_str("\\mu "),
            'Ω' => out.push_str("\\Omega "),
            '%' => out.push_str("\\%"),
            '·' => out.push_str("\\cdot "),
            '−' => out.push('-'),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_units_are_in_their_order() {
        assert!(UNITS.windows(2).all(|two| two[0].0 < two[1].0));
    }

    #[test]
    fn a_measure_is_one_in_a_formula() {
        assert_eq!(
            measure_tex("3 × 10⁻¹⁵ m²"),
            r"3\,\times \,10^{-15}\,\mathrm{m}^{2}"
        );
        assert_eq!(measure_tex("5 km/h"), r"5\,\mathrm{km}/\mathrm{h}");
        assert_eq!(
            measure_tex("1 to 2 µs"),
            r"1\,\mathrm{to}\,2\,\mu \mathrm{s}"
        );
    }
}
