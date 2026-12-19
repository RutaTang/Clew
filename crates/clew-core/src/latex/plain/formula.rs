//! A formula in letters and signs: `x_i^2` as `xᵢ²`, `\frac{a+b}{2}` as
//! `(a+b)/2`.

use std::borrow::Cow;
use std::ops::Range;

use super::super::read::{Environment, Piece, Reading, is_math};
use super::super::symbols::{doubled, lowered, raised, sign};
use super::{DEEPEST, after_name, by_number, own, said_by, skipped};

/// Stands after a name of several letters, or a script: what comes right
/// after it is set apart from it, as `cos` of `\cos\theta` is.
const NAMED: char = '\u{e0fd}';

/// Stands before a sign that is crossed out: `\not\in`.
const CROSSED: char = '\u{e0fc}';

/// The formula `range`, written out.
pub(super) fn write(reading: &Reading, range: Range<usize>, out: &mut String, depth: usize) {
    if depth < DEEPEST {
        let mut said = String::new();
        inside(reading, range, &mut said, depth + 1);
        out.push_str(&spaced(&said));
    }
}

/// The environment whose `\begin` is at `at`, written out apart from the
/// text around it, where it is a formula or a drawing; what is after it.
pub(super) fn set_apart(
    reading: &Reading,
    at: usize,
    end: usize,
    out: &mut String,
    depth: usize,
) -> Option<usize> {
    let name = reading.name(reading.begun(at)?);
    if !is_math(name) && !is_drawn(name) {
        return None;
    }
    let mut said = String::new();
    let after = environment(reading, at, end, &mut said, depth + 1)?;
    out.push(' ');
    out.push_str(&spaced(&said));
    out.push(' ');
    Some(after)
}

/// Whether the environment `name` is a drawing: nothing of it is words.
fn is_drawn(name: &str) -> bool {
    let name = name.trim_end_matches('*');
    name.contains("tikz")
        || matches!(
            name,
            "CD" | "xy" | "pspicture" | "pgfpicture" | "picture" | "forest" | "axis" | "diagram"
        )
}

/// Whether the command `name` only sizes or places a formula's parts, or
/// says in which letters they are set.
fn is_look(name: &str) -> bool {
    let sized = name.trim_start_matches(['b', 'B']).strip_prefix("ig");
    matches!(sized, Some("" | "g" | "l" | "r" | "m" | "gl" | "gr" | "gm"))
        || (name.starts_with("math") && name != "mathbb")
        || (name.starts_with("text") && name != "textstyle")
        || name.starts_with("wide")
        || matches!(
            name,
            "left"
                | "right"
                | "middle"
                | "displaystyle"
                | "textstyle"
                | "scriptstyle"
                | "scriptscriptstyle"
                | "limits"
                | "nolimits"
                | "nonumber"
                | "notag"
                | "strut"
                | "relax"
                | "allowbreak"
                | "nobreak"
                | "ensuremath"
                | "boldsymbol"
                | "bm"
                | "operatorname"
                | "mbox"
                | "hbox"
                | "overline"
                | "underline"
                | "underbrace"
                | "overbrace"
                | "hat"
                | "tilde"
                | "bar"
                | "vec"
                | "dot"
                | "ddot"
                | "check"
                | "breve"
                | "acute"
                | "grave"
                | "mkern"
                | "mskip"
                | "kern"
                | "hskip"
                | "rm"
                | "bf"
                | "it"
                | "sf"
                | "tt"
                | "cal"
                | "em"
                | "sc"
                | "sl"
                | "hline"
                | "protect"
        )
}

/// The text at `at`, of a formula, its exponents and indices raised and
/// lowered where a letter for it exists; the token after what it took.
fn text(reading: &Reading, at: usize, end: usize, out: &mut String, depth: usize) -> usize {
    let token = reading.tokens[at];
    let text = &reading.source[token.start..token.end];
    let before = at
        .checked_sub(1)
        .map_or("", |before| reading.command(before));
    let text = after_command(before, text, out);
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let moved = match c {
            '^' => raised,
            '_' => lowered,
            '\'' => {
                out.push('′');
                continue;
            }
            _ => {
                out.push(c);
                continue;
            }
        };
        // Its argument: the next letter, or the group or command after it.
        if let Some(&(_, letter)) = chars.peek()
            && !letter.is_whitespace()
        {
            chars.next();
            match moved(letter) {
                Some(small) => out.push(small),
                None => out.extend([c, letter, NAMED]),
            }
            continue;
        }
        if !text[i + 1..].trim().is_empty() {
            continue;
        }
        let mut inner = String::new();
        let mut after = at + 1;
        match reading.tokens.get(after).map(|t| t.piece) {
            Some(Piece::Open) if after < end => {
                if let Some(close) = reading.pair(after).filter(|&c| c < end) {
                    if depth < DEEPEST {
                        inside(reading, after + 1..close, &mut inner, depth + 1);
                    }
                    after = close + 1;
                }
            }
            Some(Piece::Command) if after < end => {
                after = command(reading, after, end, &mut inner, depth + 1);
            }
            _ => {}
        }
        scripted(c, &inner, out);
        return after;
    }
    at + 1
}

/// `text`, the part of a formula after the command `before`, without what is
/// the command's.
fn after_command<'t>(before: &str, text: &'t str, out: &mut String) -> &'t str {
    if !before.starts_with(char::is_alphabetic) {
        return text;
    }
    // The space that ends its name — but not that after a name of letters.
    let bare = text.trim_start();
    let letters = || sign(before).is_none_or(|sign| sign.chars().count() > 1);
    let text = match !is_look(before) && letters() && !bare.starts_with(['(', '[']) {
        true => text,
        false => bare,
    };
    match before {
        // `\left.` sizes what it does not draw.
        "left" | "right" | "middle" => text.strip_prefix('.').unwrap_or(text),
        // A length: `-14mu`.
        "mkern" | "mskip" | "kern" | "hskip" => {
            let number = text.trim_start_matches(|c: char| "+-.".contains(c) || c.is_ascii_digit());
            number.get(2..).unwrap_or("")
        }
        "mathbb" | "Bbb" => match bare.chars().next() {
            Some(letter) => {
                out.push(doubled(letter));
                &bare[letter.len_utf8()..]
            }
            None => bare,
        },
        _ => text,
    }
}

/// Writes `inner` as the exponent or the index that `mark` begins.
fn scripted(mark: char, inner: &str, out: &mut String) {
    let inner = inner.trim().trim_end_matches(NAMED);
    if inner.is_empty() {
        return;
    }
    let moved = match mark {
        '^' => raised,
        _ => lowered,
    };
    match inner.chars().map(moved).collect::<Option<String>>() {
        Some(small) => out.push_str(&small),
        None => {
            out.push(mark);
            out.push_str(&held(inner));
            out.push(NAMED);
        }
    }
}

/// `inner` as one thing of a formula: in parentheses, where it is more than
/// one sign and has none round it.
fn held(inner: &str) -> Cow<'_, str> {
    let mut depth = 0usize;
    let closed_at = inner.char_indices().find_map(|(i, c)| {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
        (depth == 0).then_some(i + c.len_utf8())
    });
    match closed_at == Some(inner.len()) {
        true => inner.into(),
        false => format!("({inner})").into(),
    }
}

/// [`write()`] of a formula's part, its signs not yet set apart.
fn inside(reading: &Reading, range: Range<usize>, out: &mut String, depth: usize) {
    let mut at = range.start;
    while at < range.end {
        let token = reading.tokens[at];
        let next = match token.piece {
            Piece::Text => text(reading, at, range.end, out, depth),
            Piece::Command => command(reading, at, range.end, out, depth),
            Piece::Align => {
                out.push(' ');
                at + 1
            }
            Piece::BracketOpen | Piece::BracketClose => {
                out.push_str(&reading.source[token.start..token.end]);
                at + 1
            }
            _ => at + 1,
        };
        at = next.max(at + 1);
    }
}

/// The command at `at`, written out; the token after it and what it took.
fn command(reading: &Reading, at: usize, end: usize, out: &mut String, depth: usize) -> usize {
    let name = reading.command(at);
    if depth > DEEPEST || is_look(name) {
        return at + 1;
    }
    if let Some(after) = environment(reading, at, end, out, depth) {
        return after;
    }
    if let Some(after) = skipped(reading, at, end) {
        return after;
    }
    if let Some((sign, after)) = by_number(reading, at, end) {
        out.push_str(&sign);
        return after;
    }
    if let Some(said) = said_by(reading, at, end) {
        inside(reading, said.open + 1..said.close, out, depth + 1);
        return said.close + 1;
    }
    let mut arguments = reading.arguments(at);
    let option = match name {
        "sqrt" | "xrightarrow" | "xleftarrow" => arguments.option(),
        _ => None,
    };
    let mut argument = || -> Option<(String, usize)> {
        let group = arguments.group().filter(|g| g.close < end)?;
        let mut inner = String::new();
        inside(reading, group.open + 1..group.close, &mut inner, depth + 1);
        Some((inner.trim().to_string(), group.close + 1))
    };
    match name {
        "frac" | "dfrac" | "tfrac" | "cfrac" | "nicefrac" | "sfrac" => {
            if let (Some((above, _)), Some((below, after))) = (argument(), argument()) {
                for (part, mark) in [(above, "/"), (below, "")] {
                    match part.contains([' ', '+', '-', '−', '=', '/', ',']) {
                        true => out.push_str(&held(&part)),
                        false => out.push_str(&part),
                    }
                    out.push_str(mark);
                }
                return after;
            }
        }
        "binom" | "dbinom" | "tbinom" => {
            if let (Some((of, _)), Some((some, after))) = (argument(), argument()) {
                out.push_str(&format!("C({of}, {some})"));
                return after;
            }
        }
        "sqrt" => {
            if let Some(of) = option {
                let mut root = String::new();
                inside(reading, of.open + 1..of.close, &mut root, depth + 1);
                out.extend(root.trim().chars().filter_map(raised));
            }
            out.push('√');
            if let Some((of, after)) = argument() {
                out.push_str(&held(&of));
                return after;
            }
            return at + 1;
        }
        "xrightarrow" | "xleftarrow" | "xRightarrow" | "xhookrightarrow" | "xmapsto"
        | "xlongequal" => {
            out.push(match name {
                "xleftarrow" => '←',
                "xRightarrow" => '⇒',
                "xhookrightarrow" => '↪',
                "xmapsto" => '↦',
                "xlongequal" => '=',
                _ => '→',
            });
            if let Some((over, after)) = argument() {
                scripted('^', &over, out);
                return after;
            }
            return at + 1;
        }
        "mathbb" | "Bbb" => {
            if let Some((letters, after)) = argument() {
                out.extend(letters.chars().map(doubled));
                return after;
            }
            return at + 1;
        }
        "mid" => {
            out.push_str(" | ");
            return after_name(reading, at);
        }
        "not" => {
            out.push(CROSSED);
            return at + 1;
        }
        // A drawing: `\xymatrix@C=1em{A \ar[r] & B}`.
        "xymatrix" | "diagram" => {
            let open = (at + 1..end.min(at + 4)).find(|&i| reading.tokens[i].piece == Piece::Open);
            if let Some(close) = open
                .and_then(|open| reading.pair(open))
                .filter(|&c| c < end)
            {
                return close + 1;
            }
        }
        _ => {}
    }
    if let Some(sign) = sign(name) {
        match sign.len() > 1 && sign.chars().all(|c| c.is_ascii_alphabetic()) {
            true => named(sign, out),
            false => out.push_str(sign),
        }
        return after_name(reading, at);
    }
    if let Some(own) = own(reading, at).filter(|_| depth < DEEPEST) {
        inside(reading, own, out, depth + 4);
        return after_name(reading, at);
    }
    // What another is given says what it is — or, where it is given
    // nothing, its name does: `\cos`.
    let mut arguments = reading.arguments(at);
    if arguments.option().is_some() {
        while arguments.option().is_some() {}
        return arguments.at;
    }
    let takes = reading
        .tokens
        .get(at + 1)
        .is_some_and(|t| t.piece == Piece::Open);
    if !takes && name.chars().all(char::is_alphabetic) && name.len() > 1 {
        named(name, out);
    }
    at + 1
}

/// Writes a function's name, apart from the letters round it.
fn named(name: &str, out: &mut String) {
    if out.ends_with(|c: char| c.is_alphanumeric() || c == ')') {
        out.push(' ');
    }
    out.push_str(name);
    out.push(NAMED);
}

/// The environment whose `\begin` is at `at`, written out row by row; what
/// is after it. None for one that is no part of a formula.
fn environment(
    reading: &Reading,
    at: usize,
    end: usize,
    out: &mut String,
    depth: usize,
) -> Option<usize> {
    let environment = reading.begun(at)?;
    let name = reading.name(environment).trim_end_matches('*');
    let after = environment.after.min(end);
    if is_drawn(name) || depth > DEEPEST {
        return Some(after);
    }
    let (open, close) = match name {
        "pmatrix" | "psmallmatrix" => ("(", ")"),
        "bmatrix" | "bsmallmatrix" => ("[", "]"),
        "Bmatrix" | "Bsmallmatrix" => ("{", "}"),
        "vmatrix" | "vsmallmatrix" => ("|", "|"),
        "Vmatrix" | "Vsmallmatrix" => ("‖", "‖"),
        "matrix" | "smallmatrix" | "array" | "cases" | "dcases" | "rcases" | "aligned"
        | "alignedat" | "gathered" | "split" | "multlined" => ("", ""),
        name if is_math(name) => ("", ""),
        _ => return None,
    };
    let rows = rows(reading, environment, end, depth);
    // (An alignment's columns are parts of one formula.)
    let aligned = name.contains("align") || matches!(name, "split" | "eqnarray" | "gathered");
    let between = if aligned { " " } else { ", " };
    let wide = !aligned && rows.iter().any(|row| row.len() > 1);
    out.push_str(open);
    let mut first = true;
    for row in rows {
        let row = row.join(between);
        if row.trim().is_empty() {
            continue;
        }
        if !first {
            let ends = out.trim_end().ends_with([',', ';', '.', ':']);
            out.push_str(match (ends, wide) {
                (true, _) => " ",
                (false, true) => "; ",
                (false, false) => ", ",
            });
        }
        out.push_str(row.trim());
        first = false;
    }
    out.push_str(close);
    Some(after)
}

/// The cells of each row of `environment`, written out.
fn rows(
    reading: &Reading,
    environment: &Environment,
    end: usize,
    depth: usize,
) -> Vec<Vec<String>> {
    let mut at = environment.body;
    let end = environment.end.min(end);
    // `\begin{array}{lcl}`
    if matches!(
        reading.name(environment).trim_end_matches('*'),
        "array" | "alignat" | "alignedat" | "xalignat"
    ) {
        let mut arguments = reading.arguments(at.saturating_sub(1));
        arguments.option();
        if arguments.group().is_some() {
            at = arguments.at.min(end);
        }
    }
    let mut rows = vec![Vec::new()];
    let mut from = at;
    let cell = |range: Range<usize>| {
        let mut out = String::new();
        inside(reading, range, &mut out, depth + 1);
        out.trim().to_string()
    };
    while at < end {
        let ends_row = reading.command(at) == "\\";
        if ends_row || reading.tokens[at].piece == Piece::Align {
            if let Some(row) = rows.last_mut() {
                row.push(cell(from..at));
            }
            if ends_row {
                rows.push(Vec::new());
            }
            at += 1;
            // `\\[2pt]`, `\\*`
            if ends_row {
                let mut arguments = reading.arguments(at - 1);
                arguments.star();
                arguments.option();
                at = arguments.at.max(at);
            }
            from = at;
            continue;
        }
        at = match reading.tokens[at].piece {
            Piece::Open => reading.pair(at).map_or(at + 1, |close| close + 1),
            Piece::Command => reading.begun(at).map_or(at + 1, |inner| inner.after),
            _ => at + 1,
        };
    }
    if let Some(row) = rows.last_mut() {
        row.push(cell(from..end.max(from)));
    }
    for row in &mut rows {
        row.retain(|cell| !cell.is_empty());
    }
    rows
}

/// A formula in letters, its signs set apart as TeX sets them: `f:A→ B` as
/// `f: A → B`, `∑ᵢaᵢ=1` as `∑ᵢ aᵢ = 1`.
pub fn spaced(formula: &str) -> String {
    let relates = |c: char| {
        matches!(c, '←'..='⇿' | '⟵'..='⟿')
            || "=≠≤≥⩽⩾≲≳∈∉∋⊂⊃⊆⊇⊈⊊⊋⊏⊑⊒≔≕⩴≐≜≡≢≅≇≃≈≊∼≁∝≪≫≺≻⪯⪰⊢⊣⊨⊩⊪⊬⊭∣∤∦⋈⊲⊳⊴⊵".contains(c)
    };
    let joins = |c: char| "×÷±∓∘·∗⋆∧∨∪∩⊕⊖⊗⊘⊙∖⊎⊔⊓⋉⋊⊠⊞⨿≀⋄".contains(c);
    let gathers = |c: char| "∑∏∐∫∬∭∮⋃⋂⨁⨂⨀⋁⋀⨄⨆".contains(c);
    let script = |c: char| matches!(c, '²' | '³' | '¹' | 'ʰ'..='ˡ' | 'ˢ' | 'ˣ' | 'ᴬ'..='ᶿ' | '⁰'..='ₜ' | 'ⱼ' | 'ⱽ');
    let signs: Vec<char> = formula.trim().chars().collect();
    let mut out = String::with_capacity(formula.len() + 8);
    // Whether a space stands before what is next, if something is.
    let mut gap = false;
    // Whether what is before is a name.
    let mut named = false;
    let mut at = 0;
    while let Some(&c) = signs.get(at) {
        at += 1;
        if c.is_whitespace() {
            gap = true;
            continue;
        }
        if c == NAMED {
            named = true;
            continue;
        }
        // (A name's scripts stand against it, and what comes after apart.)
        if named && !script(c) {
            gap |= c.is_alphanumeric();
            named = false;
        }
        let c = match c {
            CROSSED => {
                at += signs[at..].iter().take_while(|c| c.is_whitespace()).count();
                let Some(&of) = signs.get(at) else { break };
                at += 1;
                crossed(of)
            }
            c => c,
        };
        let last = out.chars().next_back();
        let opened = last.is_none_or(|last| "([{⟨⌈⌊⟦^_".contains(last));
        let next = signs.get(at);
        let own_space = (relates(c) || joins(c) || c == ':' && next.is_some_and(|&n| relates(n)))
            && !opened
            && last != Some(',');
        // (`:=` and `≤` before another sign of their kind: one sign.)
        let one = last.is_some_and(|last| relates(last) || last == ':') && relates(c);
        if (gap && !opened && !one || own_space && !one) && !"),]}⟩⌉⌋⟧".contains(c) {
            out.push(' ');
        }
        out.push(c);
        // (A `:` typed against what it gives a type is set so: `f: A`.)
        let types = c == ':'
            && last.is_some_and(|last| last != ':')
            && next.is_some_and(|next| !next.is_ascii_digit() && !":,)]}".contains(*next));
        // (`(x,y)` as `(x, y)`, and not `1,000`.)
        let digits = last
            .zip(next.copied())
            .is_some_and(|(a, b)| a.is_ascii_digit() && b.is_ascii_digit());
        let lists = matches!(c, ',' | ';') && !digits;
        gap = own_space || relates(c) && !opened || types || lists;
        if !gathers(c) && !relates(c) && !joins(c) {
            continue;
        }
        // Its scripts, and then what it gathers or relates.
        loop {
            let next = at + signs[at..].iter().take_while(|c| c.is_whitespace()).count();
            match signs.get(next) {
                Some(&c) if script(c) => {
                    out.push(c);
                    at = next + 1;
                }
                Some(&mark @ ('_' | '^')) if next + 1 < signs.len() => {
                    let end = script_end(&signs, next + 1);
                    let held: String = signs[next + 1..end].iter().collect();
                    out.push(mark);
                    out.push_str(&spaced(&held));
                    at = end;
                }
                _ => break,
            }
        }
        gap |= gathers(c);
    }
    out
}

/// `c` crossed out.
fn crossed(c: char) -> char {
    const FROM: &str = "=∈∋⊂⊃⊆⊇≡∼≃≅≈≤≥<>∃|∣∥⊢⊨→⇒⇔";
    const TO: &str = "≠∉∌⊄⊅⊈⊉≢≁≄≇≉≰≱≮≯∄∤∤∦⊬⊭↛⇏⇎";
    let at = FROM.chars().position(|from| from == c);
    at.and_then(|at| TO.chars().nth(at)).unwrap_or(c)
}

/// Where the script that begins at `at` ends: after its one sign, or after
/// the parenthesis that closes the one it begins with.
fn script_end(signs: &[char], at: usize) -> usize {
    let mut depth = 0usize;
    for (i, c) in signs.iter().enumerate().skip(at) {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 {
            return i + 1;
        }
    }
    signs.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::latex::plain_text;

    #[test]
    fn a_formulas_signs_are_set_apart() {
        for (formula, set) in [
            ("f:A→ B", "f: A → B"),
            ("f : A → B", "f : A → B"),
            ("x=y", "x = y"),
            ("= y", "= y"),
            ("x :=y", "x := y"),
            ("x:≡ y", "x :≡ y"),
            ("x ≤= y", "x ≤= y"),
            ("A× B⊆ C", "A × B ⊆ C"),
            ("∑ᵢaᵢ=1", "∑ᵢ aᵢ = 1"),
            ("∑_(x∈X)^n f(x)", "∑_(x ∈ X)^n f(x)"),
            ("⋃A", "⋃ A"),
            ("n+1", "n+1"),
            ("x^∗", "x^∗"),
            ("(−1, ±1)", "(−1, ±1)"),
            ("g∘f(x,y)", "g ∘ f(x, y)"),
            ("1,000", "1,000"),
            ("a:b:1", "a: b:1"),
            ("x::y", "x::y"),
            ("f:∏ᵢAᵢ", "f: ∏ᵢ Aᵢ"),
            ("a=_A b", "a =_A b"),
            ("X ×_(C→ D)Y", "X ×_(C → D) Y"),
            ("{x|x∈ A}", "{x|x ∈ A}"),
            ("∑_", "∑ _"),
            ("", ""),
        ] {
            assert_eq!(spaced(formula), set, "{formula}");
        }
    }

    #[test]
    fn a_formula_is_written_in_letters() {
        let mut wrong = Vec::new();
        for (formula, set) in [
            (r"x_i^2 + y_{i+1}^{n}", "xᵢ² + yᵢ₊₁ⁿ"),
            (r"\mathcal{L}(\theta) = \mathcal L_0 f'", "L(θ) = L₀ f′"),
            (r"\mathbb R^n \to \mathbb{C}", "ℝⁿ → ℂ"),
            (r"\rho\sin\varphi\cos\theta", "ρ sin φ cos θ"),
            (r"\cos (x) + \max_{i} a_i", "cos(x) + maxᵢ aᵢ"),
            (r"f_g g", "f_g g"),
            (r"\left( \frac{a+b}{2} \right. c", "((a+b)/2 c"),
            (r"\frac{\partial f}{\partial x}", "∂f/∂x"),
            (r"\sqrt{x+1} \sqrt[3]{y}", "√(x+1) ³√y"),
            (r"\binom{n}{k}", "C(n, k)"),
            (
                r"A \xrightarrow{f} B \xrightarrow{d_1} C",
                "A →ᶠ B →^(d₁) C",
            ),
            (r"x \not\in A \not= B", "x ∉ A ≠ B"),
            (r"\{ x \mid x>0 \}", "{x | x>0}"),
            (r"a \mkern-14mu b", "a b"),
            (r"{\rm Hom}(A,B)", "Hom(A, B)"),
            (r"\operatorname{id} x", "id x"),
            (r"A \stackrel{\text{def}}{=} B", "A = B"),
            (
                r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}",
                "(a, b; c, d)",
            ),
            (r"\begin{bmatrix} x \\[2pt] y \end{bmatrix}", "[x, y]"),
            (
                r"\begin{array}{cc} 1 & 0 \\ 0 & 1 \\ \end{array}",
                "1, 0; 0, 1",
            ),
            (
                r"f(x) = \begin{cases} 0 & \text{if } x<0 \\ 1 & \text{otherwise} \end{cases}",
                "f(x) = 0, if x<0; 1, otherwise",
            ),
            (
                r"\begin{aligned} a &= b \\ c &= d, \\ e &= f \end{aligned}",
                "a = b, c = d, e = f",
            ),
        ] {
            let said = plain_text(&format!("${formula}$"));
            if said != set {
                wrong.push(format!("{formula}: {said:?}, not {set:?}"));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
        let apart = "So\n\\begin{align*}\n a &= b \\\\\n c &= d.\n\\end{align*}\nAnd on.";
        assert_eq!(plain_text(apart), "So a = b, c = d. And on.");
    }
}
