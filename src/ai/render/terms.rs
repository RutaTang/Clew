//! A formula in terms the renderer knows: LaTeX has more commands than it,
//! and reads some things it does not.

use std::borrow::Cow;
use std::ops::Range;

/// Commands of LaTeX's the renderer does not have, each said in ones it has.
/// A formula that uses one is given them first.
pub(super) const COMMANDS: &[(&str, &str)] = &[
    // A name with a meaning already may be given another.
    ("\\newcommand", r"\def\newcommand{\providecommand}"),
    (
        "\\DeclareMathOperator",
        r"\def\DeclareMathOperator{\@ifstar{\clewoperator*}{\clewoperator{}}}\def\clewoperator#1#2#3{\def#2{\operatorname#1{#3}}}",
    ),
    // What is told a page, not its reader.
    ("\\label", r"\def\label#1{}"),
    ("\\require", r"\def\require#1{}"),
    (
        "\\vspace",
        r"\def\vspace{\@ifstar{\clewgone}{\clewgone}}\def\clewgone#1{}",
    ),
    ("\\leftroot", r"\def\leftroot#1{}"),
    ("\\uproot", r"\def\uproot#1{}"),
    ("\\ensuremath", r"\def\ensuremath#1{#1}"),
    ("\\mspace", r"\def\mspace#1{\mskip#1}"),
    ("\\idotsint", r"\def\idotsint{\int\!\cdots\!\int}"),
    ("\\iiiint", r"\def\iiiint{\iint\!\!\!\iint}"),
    (
        "\\fint",
        r"\def\fint{\mathop{\mathchoice{\mathrlap{\mkern4.5mu-}}{\mathrlap{\mkern2mu\textstyle-}}{\mathrlap{\mkern2mu\scriptstyle-}}{\mathrlap{\mkern2mu\scriptscriptstyle-}}\int}\nolimits}",
    ),
    // Its limits under it, where it has the room. The renderer's own are
    // beside it.
    (
        "\\mathop",
        r"\def\mathop#1{\operatorname*{\mathnormal{#1}}}",
    ),
    ("\\bigtimes", r"\def\bigtimes{\operatorname*{\Large\times}}"),
    ("\\prescript", r"\def\prescript#1#2#3{{}^{#1}_{#2}{#3}}"),
    (
        "\\sideset",
        r"\def\sideset#1#2#3{\operatorname*{\mathnormal{{\vphantom{#3}#1}{#3\nolimits#2}}}\limits}",
    ),
    ("\\nicefrac", r"\def\nicefrac#1#2{{}^{#1}\!/_{#2}}"),
    ("\\sfrac", r"\def\sfrac#1#2{{}^{#1}\!/_{#2}}"),
    ("\\flatfrac", r"\def\flatfrac#1#2{{#1}/{#2}}"),
    ("\\abs", r"\def\abs#1{\left|#1\right|}"),
    ("\\norm", r"\def\norm#1{\left\lVert#1\right\rVert}"),
    ("\\cancelto", r"\def\cancelto#1#2{\cancel{#2}^{\;#1}}"),
    ("\\widering", r"\def\widering#1{\overset{\circ}{#1}}"),
    ("\\cramped", r"\def\cramped#1{#1}"),
    ("\\shoveleft", r"\def\shoveleft#1{#1}"),
    ("\\shoveright", r"\def\shoveright#1{#1}"),
    ("\\smashoperator", r"\def\smashoperator#1{#1}"),
    // Boxes, whatever their size.
    ("\\scalebox", r"\def\scalebox#1#2{\text{#2}}"),
    ("\\resizebox", r"\def\resizebox#1#2#3{\text{#3}}"),
    ("\\parbox", r"\def\parbox#1#2{\text{#2}}"),
    ("\\centerline", r"\def\centerline#1{\text{#1}}"),
    ("\\vbox", r"\def\vbox#1{\text{#1}}"),
    // Words between the lines of a formula, a line of their own.
    ("\\intertext", r"\def\intertext#1{\text{#1}\\}"),
    ("\\shortintertext", r"\def\shortintertext#1{\text{#1}\\}"),
    // Plain TeX's, which take their rows as an argument.
    ("\\matrix", r"\def\matrix#1{\begin{matrix}#1\end{matrix}}"),
    (
        "\\pmatrix",
        r"\def\pmatrix#1{\begin{pmatrix}#1\end{pmatrix}}",
    ),
    ("\\cases", r"\def\cases#1{\begin{cases}#1\end{cases}}"),
    (
        "\\eqalign",
        r"\def\eqalign#1{\begin{aligned}#1\end{aligned}}",
    ),
    (
        "\\displaylines",
        r"\def\displaylines#1{\begin{gathered}#1\end{gathered}}",
    ),
];

/// Commands that are others the renderer has, or a sign it draws.
pub(super) const SAME: &[(&str, &str)] = &[
    ("\\mbox", "\\text"),
    ("\\makebox", "\\text"),
    ("\\framebox", "\\fbox"),
    ("\\mathcolor", "\\textcolor"),
    ("\\mathbbm", "\\mathbb"),
    ("\\mathbbmss", "\\mathbb"),
    ("\\mathds", "\\mathbb"),
    ("\\mathup", "\\mathrm"),
    ("\\mathbfit", "\\boldsymbol"),
    ("\\mathbfsf", "\\mathbf"),
    ("\\scr", "\\mathscr"),
    ("\\strut", "\\mathstrut"),
    ("\\qed", "\\square"),
    ("\\hdots", "\\ldots"),
    ("\\overarc", "\\overgroup"),
    ("\\overparen", "\\overgroup"),
    ("\\wideparen", "\\overgroup"),
    ("\\underparen", "\\undergroup"),
    ("\\undertilde", "\\utilde"),
    ("\\accentset", "\\overset"),
    ("\\varoint", "\\oint"),
    ("\\nsubset", "\\not\\subset"),
    ("\\nsupset", "\\not\\supset"),
    ("\\Perp", "\\perp\\!\\!\\!\\perp"),
    ("\\indep", "\\perp\\!\\!\\!\\perp"),
    ("\\independent", "\\perp\\!\\!\\!\\perp"),
    ("\\Q", "\\mathbb{Q}"),
    ("\\C", "\\mathbb{C}"),
    ("\\relbar", "\\mathrel{-}"),
    ("\\Relbar", "\\mathrel{=}"),
    ("\\joinrel", "\\mathrel{\\mkern-3mu}"),
    ("\\arrowvert", "\\vert"),
    ("\\toprule", "\\hline"),
    ("\\midrule", "\\hline"),
    ("\\bottomrule", "\\hline"),
    ("\\celsius", "{}^{\\circ}\\mathrm{C}"),
    ("\\textdegree", "\\degree"),
    ("\\textbullet", "\\TextOrMath{•}{\\bullet}"),
    ("\\textendash", "–"),
    ("\\textemdash", "—"),
    ("\\texttrademark", "™"),
    ("\\euro", "€"),
    ("\\ss", "ß"),
    ("\\ae", "æ"),
    ("\\AE", "Æ"),
    ("\\oe", "œ"),
    ("\\OE", "Œ"),
    ("\\o", "ø"),
    ("\\O", "Ø"),
    ("\\l", "ł"),
    ("\\L", "Ł"),
    ("\\i", "ı"),
    ("\\j", "ȷ"),
];

/// Commands that say how a page is set, and nothing in a formula.
pub(super) const SILENT: &[&str] = &[
    "\\hfil",
    "\\hss",
    "\\noindent",
    "\\centering",
    "\\par",
    "\\bigskip",
    "\\medskip",
    "\\smallskip",
    "\\xspace",
    "\\protect",
    "\\break",
    "\\linebreak",
    "\\displaybreak",
    "\\null",
];

/// Environments of LaTeX's the renderer does not have or sets otherwise, and
/// what each begins and ends as. Those that number their lines are set as the
/// ones that do not: a formula is typeset on its own, and every one of them
/// was number (1).
pub(super) const ENVIRONMENTS: &[(&str, &str, &str)] = &[
    ("equation", "equation*", "equation*"),
    ("align", "align*", "align*"),
    ("alignat", "alignat*", "alignat*"),
    ("gather", "gather*", "gather*"),
    ("flalign", "align*", "align*"),
    ("flalign*", "align*", "align*"),
    ("multline", "gather*", "gather*"),
    ("multline*", "gather*", "gather*"),
    ("multlined", "gathered", "gathered"),
    ("lgathered", "gathered", "gathered"),
    ("rgathered", "gathered", "gathered"),
    ("eqnarray", "darray}{rcl", "darray"),
    ("eqnarray*", "darray}{rcl", "darray"),
    ("cases*", "cases", "cases"),
    ("dcases*", "dcases", "dcases"),
    ("rcases*", "rcases", "rcases"),
];

/// What is written otherwise whole: a pair of small brackets round a small
/// matrix, brackets struck twice, an environment that is only a formula.
pub(super) const WHOLE: &[(&str, &str)] = &[
    ("\\begin{psmallmatrix}", "\\left(\\begin{smallmatrix}"),
    ("\\end{psmallmatrix}", "\\end{smallmatrix}\\right)"),
    ("\\begin{bsmallmatrix}", "\\left[\\begin{smallmatrix}"),
    ("\\end{bsmallmatrix}", "\\end{smallmatrix}\\right]"),
    ("\\begin{Bsmallmatrix}", "\\left\\{\\begin{smallmatrix}"),
    ("\\end{Bsmallmatrix}", "\\end{smallmatrix}\\right\\}"),
    ("\\begin{vsmallmatrix}", "\\left|\\begin{smallmatrix}"),
    ("\\end{vsmallmatrix}", "\\end{smallmatrix}\\right|"),
    ("\\begin{Vsmallmatrix}", "\\left\\|\\begin{smallmatrix}"),
    ("\\end{Vsmallmatrix}", "\\end{smallmatrix}\\right\\|"),
    ("\\begin{displaymath}", ""),
    ("\\end{displaymath}", ""),
    ("\\begin{math}", ""),
    ("\\end{math}", ""),
    ("\\left\\llbracket", "\\left[\\!\\left["),
    ("\\right\\rrbracket", "\\right]\\!\\right]"),
    ("\\bigl\\llbracket", "\\bigl[\\!\\bigl["),
    ("\\bigr\\rrbracket", "\\bigr]\\!\\bigr]"),
    ("\\Bigl\\llbracket", "\\Bigl[\\!\\Bigl["),
    ("\\Bigr\\rrbracket", "\\Bigr]\\!\\Bigr]"),
];

/// An indicator function's 1, double-struck, as it is written, and as it is
/// set here: in two strokes, for no face the renderer has holds one. A plain
/// 1 is a number.
const INDICATORS: [&str; 7] = [
    "\\mathbb{1}",
    "\\mathbb 1",
    "\\mathbbm{1}",
    "\\mathbbm 1",
    "\\mathds{1}",
    "\\mathds 1",
    "𝟙",
];
const INDICATOR: &str = r"{1\mkern-4.6mu\mathrm{l}}";

/// Which of its lines an environment stands on, after its name: here always
/// its middle, and the words for another were drawn in it.
const ON_LINES: [&str; 3] = ["}[t]", "}[c]", "}[b]"];

/// The commands that set words; and as each is written here, and ends. A
/// number is set in words too, in brackets unless it says not.
const WORDS: [(&str, &str, &str); 12] = [
    ("\\text", "\\text{", "}"),
    ("\\textrm", "\\textrm{", "}"),
    ("\\textbf", "\\textbf{", "}"),
    ("\\textit", "\\textit{", "}"),
    ("\\textsc", "\\textsc{", "}"),
    ("\\texttt", "\\texttt{", "}"),
    ("\\textsf", "\\textsf{", "}"),
    ("\\textnormal", "\\textnormal{", "}"),
    ("\\mbox", "\\text{", "}"),
    ("\\hbox", "\\text{", "}"),
    ("\\tag", "\\tag*{\\text{(", ")}}"),
    ("\\tag*", "\\tag*{\\text{", "}}"),
];

/// The commands that take arguments, and how many. TeX needs no braces round
/// one of them where it is another's argument: `\hat\mathbf{x}`,
/// `x_\operatorname{max}`.
const ARGUED: &[(&str, usize)] = &[
    ("acute", 1),
    ("bar", 1),
    ("binom", 2),
    ("bm", 1),
    ("boldsymbol", 1),
    ("boxed", 1),
    ("breve", 1),
    ("check", 1),
    ("dbinom", 2),
    ("ddot", 1),
    ("dfrac", 2),
    ("dot", 1),
    ("ensuremath", 1),
    ("frac", 2),
    ("grave", 1),
    ("hat", 1),
    ("hphantom", 1),
    ("mathbb", 1),
    ("mathbbm", 1),
    ("mathbf", 1),
    ("mathbfit", 1),
    ("mathbin", 1),
    ("mathcal", 1),
    ("mathds", 1),
    ("mathfrak", 1),
    ("mathit", 1),
    ("mathnormal", 1),
    ("mathop", 1),
    ("mathord", 1),
    ("mathrel", 1),
    ("mathring", 1),
    ("mathrm", 1),
    ("mathscr", 1),
    ("mathsf", 1),
    ("mathtt", 1),
    ("mathup", 1),
    ("mbox", 1),
    ("operatorname", 1),
    ("overbrace", 1),
    ("overleftarrow", 1),
    ("overline", 1),
    ("overrightarrow", 1),
    ("overset", 2),
    ("phantom", 1),
    ("pmb", 1),
    ("smash", 1),
    ("sqrt", 1),
    ("stackrel", 2),
    ("tbinom", 2),
    ("text", 1),
    ("textbf", 1),
    ("textcolor", 2),
    ("textit", 1),
    ("textnormal", 1),
    ("textrm", 1),
    ("textsc", 1),
    ("textsf", 1),
    ("texttt", 1),
    ("tfrac", 2),
    ("tilde", 1),
    ("underbrace", 1),
    ("underline", 1),
    ("underset", 2),
    ("vec", 1),
    ("vphantom", 1),
    ("widehat", 1),
    ("widetilde", 1),
];

/// The commands that may be given how large they are in brackets, and how
/// many groups come before that. (The renderer reads no brackets of a command
/// made for it.)
const SIZED: [(&str, usize); 5] = [
    ("\\parbox", 0),
    ("\\makebox", 0),
    ("\\framebox", 0),
    ("\\smashoperator", 0),
    ("\\scalebox", 1),
];

/// How many columns a cell goes over at most.
const WIDEST: usize = 64;

/// `tex` in terms the renderer knows: its environments and commands
/// ([`ENVIRONMENTS`], [`COMMANDS`]), and what is only written another way.
pub(super) fn known(tex: &str) -> Cow<'_, str> {
    if !tex.contains(['\\', '𝟙']) {
        return tex.into();
    }
    let mut set = words_as_written(tex);
    for written in INDICATORS {
        if set.contains(written) {
            set = set.replace(written, INDICATOR).into();
        }
    }
    for (written, as_) in WHOLE {
        if set.contains(written) {
            set = set.replace(written, as_).into();
        }
    }
    if set.contains("\\begin{") {
        for name in ["aligned", "alignedat", "gathered", "multlined", "array"] {
            for on in ON_LINES {
                let written = format!("\\begin{{{name}{on}");
                if set.contains(&written) {
                    set = set.replace(&written, &format!("\\begin{{{name}}}")).into();
                }
            }
        }
        if set.contains("cases*}") {
            set = words_in_cases(&set).into();
        }
        for (name, begins, ends) in ENVIRONMENTS {
            for (mark, as_) in [("begin", begins), ("end", ends)] {
                let written = format!("\\{mark}{{{name}}}");
                if set.contains(&written) {
                    set = set.replace(&written, &format!("\\{mark}{{{as_}}}")).into();
                }
            }
        }
        set = in_columns(set);
    }
    set = in_plain_colours(set);
    set = numbered_last(set);
    set = of_any_size(set);
    set = between_its_words(set);
    set = in_braces(set);
    let mut given = String::new();
    for name in SILENT.iter().filter(|name| uses(&set, name)) {
        given.push_str(&format!("\\def{name}{{}}"));
    }
    for (name, as_) in SAME.iter().filter(|(name, _)| uses(&set, name)) {
        given.push_str(&format!("\\def{name}{{{as_}}}"));
    }
    for (_, meaning) in COMMANDS.iter().filter(|(name, _)| uses(&set, name)) {
        given.push_str(meaning);
    }
    match given.is_empty() {
        true => set,
        false => (given + &set).into(),
    }
}

/// Where the command `name` is next used, from byte `from` on: not where
/// one only begins so.
fn used(tex: &str, from: usize, name: &str) -> Option<usize> {
    tex[from..]
        .match_indices(name)
        .map(|(at, _)| from + at)
        .find(|at| !tex[at + name.len()..].starts_with(|c: char| c.is_ascii_alphabetic()))
}

fn uses(tex: &str, name: &str) -> bool {
    used(tex, 0, name).is_some()
}

/// The name of the command at byte `at`, which is a backslash: its letters,
/// or the one sign.
fn name_at(tex: &str, at: usize) -> &str {
    let rest = &tex[at + 1..];
    let letters = rest.bytes().take_while(|b| b.is_ascii_alphabetic()).count();
    let end = match letters {
        0 => rest.chars().next().map_or(0, char::len_utf8),
        letters => letters,
    };
    &rest[..end]
}

/// Past the spaces at byte `at`.
fn solid(tex: &str, at: usize) -> usize {
    at + (tex.len() - at - tex[at..].trim_start().len())
}

/// The group that comes next after byte `at`: the bytes it holds, and the
/// one after it.
fn group_at(tex: &str, at: usize) -> Option<(Range<usize>, usize)> {
    let open = solid(tex, at);
    if !tex[open..].starts_with('{') {
        return None;
    }
    let (mut depth, mut escaped) = (0usize, false);
    for (i, b) in tex[open..].bytes().enumerate() {
        match b {
            _ if std::mem::take(&mut escaped) => {}
            b'\\' => escaped = true,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some((open + 1..open + i, open + i + 1));
                }
            }
            _ => {}
        }
    }
    None
}

/// How many arguments the command `name` takes, where it is one that does.
fn argued(name: &str) -> Option<usize> {
    let at = ARGUED.binary_search_by(|(of, _)| (*of).cmp(name)).ok()?;
    Some(ARGUED[at].1)
}

/// How deep commands are followed in each other where none is in braces.
const DEEPEST: usize = 16;

/// The byte after the command at byte `at`, and after all it takes.
fn command_end(tex: &str, at: usize, deep: usize) -> usize {
    let name = name_at(tex, at);
    let mut end = at + 1 + name.len();
    let Some(takes) = argued(name).filter(|_| deep < DEEPEST) else {
        return end;
    };
    end = past_option(tex, name, end);
    for _ in 0..takes {
        match argument_after(tex, end, deep + 1) {
            Some(after) => end = after,
            None => break,
        }
    }
    end
}

/// The byte after the argument that comes next after byte `at`: a group, a
/// command with all it takes, or one sign.
fn argument_end(tex: &str, at: usize) -> Option<usize> {
    argument_after(tex, at, 0)
}

fn argument_after(tex: &str, at: usize, deep: usize) -> Option<usize> {
    let next = solid(tex, at);
    if let Some((_, after)) = group_at(tex, next) {
        return Some(after);
    }
    Some(match tex[next..].chars().next()? {
        '\\' => command_end(tex, next, deep),
        sign => next + sign.len_utf8(),
    })
}

/// Past what is in brackets after a command that may be given that, or its
/// star.
fn past_option(tex: &str, name: &str, at: usize) -> usize {
    match name {
        "sqrt" | "textcolor" if tex[at..].starts_with('[') => {
            tex[at..].find(']').map_or(at, |end| at + end + 1)
        }
        "operatorname" if tex[at..].starts_with('*') => at + 1,
        _ => at,
    }
}

/// `tex` with braces round each argument that is a command with its own.
fn in_braces(tex: Cow<'_, str>) -> Cow<'_, str> {
    let bytes = tex.as_bytes();
    // Where a brace goes, and which.
    let mut braces: Vec<(usize, char)> = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let takes = match bytes[at] {
            b'^' | b'_' => {
                at += 1;
                1
            }
            b'\\' => {
                let name = name_at(&tex, at);
                at += 1 + name.len();
                let Some(takes) = argued(name) else {
                    continue;
                };
                at = past_option(&tex, name, at);
                takes
            }
            _ => {
                at += 1;
                continue;
            }
        };
        let mut from = at;
        for _ in 0..takes {
            let begins = solid(&tex, from);
            let Some(end) = argument_end(&tex, begins) else {
                break;
            };
            if tex[begins..].starts_with('\\') && argued(name_at(&tex, begins)).is_some() {
                braces.push((begins, '{'));
                braces.push((end, '}'));
            }
            from = end;
        }
    }
    if braces.is_empty() {
        return tex;
    }
    braces.sort_by_key(|(at, _)| *at);
    let mut out = String::with_capacity(tex.len() + braces.len());
    let mut read = 0;
    for (at, brace) in braces {
        out.push_str(&tex[read..at]);
        out.push(brace);
        read = at;
    }
    out.push_str(&tex[read..]);
    out.into()
}

/// `tex`, the columns of its arrays said by their sides alone, a cell that
/// goes over several in the first of them, and no line under only some.
fn in_columns(mut tex: Cow<'_, str>) -> Cow<'_, str> {
    for array in ["\\begin{array}", "\\begin{darray}"] {
        let mut from = 0;
        while let Some(at) = tex[from..].find(array) {
            from += at + array.len();
            let Some((columns, after)) = group_at(&tex, from) else {
                continue;
            };
            let sides = sides(&tex[columns.clone()]);
            if sides != tex[columns] {
                tex = format!("{}{{{sides}}}{}", &tex[..from], &tex[after..]).into();
            }
        }
    }
    for line in ["\\cline", "\\cmidrule"] {
        while let Some(at) = used(&tex, 0, line) {
            let mut after = at + line.len();
            for (opens, closes) in [('[', ']'), ('(', ')')] {
                if tex[after..].starts_with(opens) {
                    after += tex[after..].find(closes).map_or(0, |end| end + 1);
                }
            }
            after = group_at(&tex, after).map_or(after, |(_, after)| after);
            let after = solid(&tex, after);
            tex = format!("{}{}", &tex[..at], &tex[after..]).into();
        }
    }
    const OVER: &str = "\\multicolumn";
    let mut from = 0;
    while let Some(begins) = used(&tex, from, OVER) {
        from = begins + OVER.len();
        let Some((count, after)) = group_at(&tex, from) else {
            continue;
        };
        let Some((_, after)) = group_at(&tex, after) else {
            continue;
        };
        let Some((cell, after)) = group_at(&tex, after) else {
            continue;
        };
        let count: usize = tex[count].trim().parse().unwrap_or(1);
        let more = "&".repeat(count.clamp(1, WIDEST) - 1);
        tex = format!(
            "{}{{{}}}{more}{}",
            &tex[..begins],
            &tex[cell],
            &tex[after..]
        )
        .into();
        from = begins;
    }
    tex
}

/// The columns of an array by their sides, and the lines between them:
/// `*{3}{c}@{\,}p{2cm}` is `cccl`.
fn sides(columns: &str) -> String {
    let mut out = String::new();
    let mut at = 0;
    while let Some(sign) = columns[at..].chars().next() {
        at += sign.len_utf8();
        match sign {
            'l' | 'c' | 'r' | '|' | ':' => out.push(sign),
            // What stands between two columns, or round a cell.
            '@' | '!' | '>' | '<' => {
                if let Some((_, after)) = group_at(columns, at) {
                    at = after;
                }
            }
            'p' | 'm' | 'b' | 'X' => {
                if let Some((_, after)) = group_at(columns, at) {
                    at = after;
                }
                out.push('l');
            }
            '*' => {
                let Some((count, after)) = group_at(columns, at) else {
                    continue;
                };
                let Some((of, after)) = group_at(columns, after) else {
                    continue;
                };
                let count: usize = columns[count].trim().parse().unwrap_or(1);
                let of = sides(&columns[of]);
                for _ in 0..count.min(WIDEST) {
                    if out.len() < WIDEST * 2 {
                        out.push_str(&of);
                    }
                }
                at = after;
            }
            _ => {}
        }
    }
    out
}

/// `tex`, its boxes given no sizes ([`SIZED`]).
fn of_any_size(mut tex: Cow<'_, str>) -> Cow<'_, str> {
    for (command, before) in SIZED {
        let mut from = 0;
        while let Some(begins) = used(&tex, from, command) {
            from = begins + command.len();
            let mut at = from;
            for _ in 0..before {
                at = group_at(&tex, at).map_or(at, |(_, after)| after);
            }
            while tex[at..].starts_with('[')
                && let Some(end) = tex[at..].find(']')
            {
                tex = format!("{}{}", &tex[..at], &tex[at + end + 1..]).into();
            }
        }
    }
    tex
}

/// `tex`, the number of each line at its end, wherever on it that is
/// written.
fn numbered_last(mut tex: Cow<'_, str>) -> Cow<'_, str> {
    const NUMBER: &str = "\\tag*";
    let mut from = 0;
    while let Some(begins) = used(&tex, from, "\\tag") {
        from = begins + NUMBER.len();
        let Some((_, after)) = group_at(&tex, from.min(tex.len())) else {
            break;
        };
        let end = line_end(&tex, after);
        from = end;
        if tex[after..end].trim().is_empty() {
            // (An empty line in a formula ends it, and says nothing here.)
            if tex[after..end].contains('\n') {
                tex = format!("{}{}", &tex[..after], &tex[end..]).into();
                from = after;
            }
            continue;
        }
        tex = format!(
            "{}{}{}{}",
            &tex[..begins],
            tex[after..end].trim_end(),
            &tex[begins..after],
            &tex[end..]
        )
        .into();
    }
    tex
}

/// The byte the line of a formula that goes on at byte `at` ends before.
fn line_end(tex: &str, at: usize) -> usize {
    let (mut deep, mut at) = (0usize, at);
    while let Some(c) = tex[at..].chars().next() {
        match c {
            '\\' => {
                let name = name_at(tex, at);
                match name {
                    "\\" if deep == 0 => return at,
                    "end" if deep == 0 => return at,
                    "end" => deep -= 1,
                    "begin" => deep += 1,
                    _ => {}
                }
                at += 1 + name.len();
            }
            '{' => match group_at(tex, at) {
                Some((_, after)) => at = after,
                None => return tex.len(),
            },
            c => at += c.len_utf8(),
        }
    }
    tex.len()
}

/// `tex`, plain TeX's commands that are written between what they take,
/// `\buildrel a \over b` and `\root 3 \of x`, as LaTeX's.
fn between_its_words(mut tex: Cow<'_, str>) -> Cow<'_, str> {
    for (command, word, opens, closes) in [
        ("\\buildrel", "\\over", "\\overset{", "}"),
        ("\\root", "\\of", "\\sqrt[", "]"),
    ] {
        let mut from = 0;
        while let Some(begins) = used(&tex, from, command) {
            from = begins + command.len();
            let Some(second) = used(&tex, from, word) else {
                break;
            };
            let Some(ends) = argument_end(&tex, second + word.len()) else {
                break;
            };
            let (first, of) = (&tex[from..second], &tex[second + word.len()..ends]);
            let (first, of) = (first.trim(), of.trim());
            let of = of
                .strip_prefix('{')
                .and_then(|of| of.strip_suffix('}'))
                .unwrap_or(of);
            let said = format!("{opens}{first}{closes}{{{of}}}");
            tex = format!("{}{said}{}", &tex[..begins], &tex[ends..]).into();
        }
    }
    tex
}

/// `tex`, each colour a name: `blue!50!black` is blue. (One only its document
/// knows is set in the colour it stands in.)
fn in_plain_colours(mut tex: Cow<'_, str>) -> Cow<'_, str> {
    for command in ["\\textcolor{", "\\color{", "\\colorbox{"] {
        let mut from = 0;
        while let Some(at) = tex[from..].find(command) {
            let begins = from + at;
            from = begins + command.len();
            let Some((name, after)) = group_at(&tex, from - 1) else {
                break;
            };
            let name = &tex[name];
            let plain = name.split('!').next().unwrap_or("").trim();
            let named = !plain.is_empty() && plain.bytes().all(|b| b.is_ascii_alphabetic());
            if name == plain && named || name.starts_with('#') {
                continue;
            }
            let colour = match (named, command) {
                (true, _) => format!("{command}{plain}}}"),
                (false, "\\colorbox{") => "\\text".to_string(),
                (false, _) => String::new(),
            };
            tex = format!("{}{colour}{}", &tex[..begins], &tex[after..]).into();
            from = begins + colour.len();
        }
    }
    tex
}

/// `tex`, what the rows of its `cases*` say after their signs set in words:
/// `x & if $x > 0$`.
fn words_in_cases(tex: &str) -> String {
    let mut out = String::with_capacity(tex.len() + 16);
    let mut rest = tex;
    while let Some(at) = rest.find("cases*}") {
        let (before, from) = rest.split_at(at + "cases*}".len());
        out.push_str(before);
        rest = from;
        let begins = before
            .rfind('\\')
            .is_some_and(|at| before[at..].starts_with("\\begin"));
        if !begins {
            continue;
        }
        let ends = rest
            .find("cases*}")
            .map(|at| rest[..at].rfind('\\').unwrap_or(0));
        let (body, after) = rest.split_at(ends.unwrap_or(rest.len()));
        let rows: Vec<String> = apart(body, "\\\\")
            .into_iter()
            .map(|row| match apart(row, "&").as_slice() {
                [first, words] if !words.trim().is_empty() => {
                    format!("{first}&\\text{{{}}}", words.trim())
                }
                _ => row.to_string(),
            })
            .collect();
        out.push_str(&rows.join("\\\\"));
        rest = after;
    }
    out.push_str(rest);
    out
}

/// `tex` cut at each `sign` that is in no group.
fn apart<'a>(tex: &'a str, sign: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let (mut depth, mut from, mut at) = (0usize, 0, 0);
    while let Some(c) = tex[at..].chars().next() {
        if depth == 0 && tex[at..].starts_with(sign) {
            out.push(&tex[from..at]);
            at += sign.len();
            from = at;
            continue;
        }
        match c {
            '\\' => at += 1 + name_at(tex, at).len(),
            c => {
                match c {
                    '{' => depth += 1,
                    '}' => depth = depth.saturating_sub(1),
                    _ => {}
                }
                at += c.len_utf8();
            }
        }
    }
    out.push(&tex[from..]);
    out
}

/// `tex`, the signs in its words (`\text{batch_size}`) escaped: on a page
/// that shows mathematics they are as they are written there, and here one
/// of them was a mistake, and the formula its TeX.
fn words_as_written(tex: &str) -> Cow<'_, str> {
    // In what a command is defined as, `#1` is what it is given.
    let defines = [
        "\\newcommand",
        "\\renewcommand",
        "\\providecommand",
        "\\def",
    ];
    let defines = defines.iter().any(|command| tex.contains(command));
    let given = |at: usize| defines && tex[at + 1..].starts_with(|c: char| c.is_ascii_digit());
    let mut out = String::new();
    let mut read = 0;
    let mut at = 0;
    while let Some(next) = tex[at..].find('\\') {
        at += next;
        let words = WORDS.iter().find_map(|(command, opens, closes)| {
            let after = solid(
                tex,
                at + tex[at..].strip_prefix(command).map(|_| command.len())?,
            );
            tex[after..]
                .starts_with('{')
                .then_some((after + 1, opens, closes))
        });
        let Some((begins, opens, closes)) = words else {
            // Past the sign it escapes, if it is one.
            at += 1;
            at += tex[at..].chars().next().map_or(0, char::len_utf8);
            continue;
        };
        out.push_str(&tex[read..at]);
        out.push_str(opens);
        at = begins;
        read = at;
        let (mut depth, mut escaped, mut math) = (1, false, false);
        for (i, c) in tex[at..].char_indices() {
            let sign = match c {
                // (In the formula just written.)
                _ if at + i < read => continue,
                _ if std::mem::take(&mut escaped) => continue,
                '\\' => {
                    const FORMULA: &str = "\\ensuremath";
                    let formula = tex[at + i..]
                        .strip_prefix(FORMULA)
                        .filter(|_| !math)
                        .and_then(|_| group_at(tex, at + i + FORMULA.len()));
                    match formula {
                        Some((inner, after)) => {
                            out.push_str(&format!("{}${}$", &tex[read..at + i], &tex[inner]));
                            read = after;
                        }
                        None => escaped = true,
                    }
                    continue;
                }
                '{' => {
                    depth += 1;
                    continue;
                }
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        out.push_str(&tex[read..at + i]);
                        out.push_str(closes);
                        at += i + 1;
                        read = at;
                        break;
                    }
                    continue;
                }
                '$' => {
                    math = !math;
                    continue;
                }
                '#' if given(at + i) => continue,
                '_' | '&' | '#' if !math => "\\",
                '^' if !math => "\\textasciicircum ",
                _ => continue,
            };
            out.push_str(&tex[read..at + i]);
            out.push_str(sign);
            // The sign itself, where it is only escaped.
            read = at + i + usize::from(c == '^');
        }
        if depth > 0 {
            break;
        }
    }
    if out.is_empty() {
        return tex.into();
    }
    out.push_str(&tex[read..]);
    out.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_commands_are_in_their_order() {
        assert!(ARGUED.windows(2).all(|two| two[0].0 < two[1].0));
    }

    #[test]
    fn an_argument_is_put_in_braces() {
        let set = |tex: &str| in_braces(Cow::from(tex.to_string())).into_owned();
        assert_eq!(set(r"\hat\mathbf{x}"), r"\hat{\mathbf{x}}");
        assert_eq!(set(r"\hat \bar\mathbf x y"), r"\hat {\bar{\mathbf x}} y");
        assert_eq!(
            set(r"x_\operatorname*{max}^\frac12"),
            r"x_{\operatorname*{max}}^{\frac12}"
        );
        assert_eq!(set(r"x^\sqrt[3]{2}"), r"x^{\sqrt[3]{2}}");
        assert_eq!(set(r"\frac\mathbf{x}\alpha"), r"\frac{\mathbf{x}}\alpha");
        // What is right as it is written.
        for same in [
            r"x^\prime{y}",
            r"\frac12",
            r"\hat{x}_\alpha",
            r"\hat",
            r"x_",
            r"\mathbf{",
        ] {
            assert_eq!(set(same), same);
        }
    }

    #[test]
    fn an_array_is_said_by_the_sides_of_its_columns() {
        assert_eq!(sides(r"*{3}{c}"), "ccc");
        assert_eq!(sides(r"|l@{\quad}>{\bf}p{2cm}|*{2}{r|}"), "|ll|r|r|");
        assert!(sides("*{900000}{*{900000}{c}}").len() <= 2 * WIDEST);
        let over = in_columns(r"\begin{array}{lcr}\multicolumn{2}{c}{a} & b\end{array}".into());
        assert_eq!(over, r"\begin{array}{lcr}{a}& & b\end{array}");
        let under = in_columns(r"a \\ \cmidrule[1pt](lr){1-2} \cline{3-4}\hline b \cline".into());
        assert_eq!(under, r"a \\ \hline b ");
    }

    #[test]
    fn a_colour_only_a_document_knows_is_none() {
        let set = |tex: &str| in_plain_colours(Cow::from(tex.to_string())).into_owned();
        assert_eq!(set(r"\textcolor{blue!50!black}{x}"), r"\textcolor{blue}{x}");
        assert_eq!(
            set(r"\textcolor{our-hue}{x} + \color{hue_2} y"),
            r"{x} +  y"
        );
        assert_eq!(set(r"\colorbox{tint-1}{x}"), r"\text{x}");
        assert_eq!(set(r"\textcolor{mine}{x}"), r"\textcolor{mine}{x}");
        assert_eq!(
            set(r"\color{red} x \color[rgb]{1,0,0} y"),
            r"\color{red} x \color[rgb]{1,0,0} y"
        );
    }

    #[test]
    fn a_number_is_at_the_end_of_its_line() {
        let set = |tex: &str| numbered_last(Cow::from(tex.to_string())).into_owned();
        assert_eq!(set(r"\tag*{1} x = y"), r" x = y\tag*{1}");
        assert_eq!(
            set(r"\begin{align}\tag*{1} a &= {b \\ c} \\ d \tag*{2}\\ e\end{align}"),
            r"\begin{align} a &= {b \\ c}\tag*{1}\\ d \tag*{2}\\ e\end{align}"
        );
        assert_eq!(set("x\\tag*{1}\n\n"), "x\\tag*{1}");
        for same in [r"x \tag*{1}", r"\tag*{1", r"\tag", r"\tag*"] {
            assert_eq!(set(same), same);
        }
    }

    #[test]
    fn the_words_of_a_case_are_words() {
        assert_eq!(
            words_in_cases(r"\begin{cases*} x & if $x > 0$\\ {a & b} & c \\ d\end{cases*} y"),
            r"\begin{cases*} x &\text{if $x > 0$}\\ {a & b} &\text{c}\\ d\end{cases*} y"
        );
    }
}
