//! A Lean term cut into tokens, by Lean's own rules for what a name is.
//! A character no rule here knows fails the whole term: what cannot be
//! read is left as Lean wrote it, never guessed at.

/// One token of a term.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Tok {
    /// A name, its dots included: `x`, `Nat.succ`, `x✝`, `h₁`, `ℝ≥0`.
    Ident(String),
    /// A number as written.
    Num(String),
    /// A string or character literal, quotes included.
    Str(String),
    /// A symbol of [`SYMBOLS`].
    Sym(&'static str),
    /// An operator written with marks of its own: `→ₗ[`, `≃+*`.
    Deco(Decorated),
    /// Marks set above the line straight after a term (`⁻¹`, `ᶜ`, `ᵒᵖ`),
    /// as TeX.
    Sup(String),
    /// Marks set under the line straight after a bracket (`‖x‖₊`), as TeX.
    Sub(String),
    /// `.name` or `.1` straight after a term.
    Field(String),
}

/// A token and the blanks round it: Lean reads `|x|` and `f '' s` by them.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Token {
    pub tok: Tok,
    pub space_before: bool,
    pub space_after: bool,
}

/// An operator written with marks of its own, some with an argument in
/// brackets after it: `M →ₗ[R] N`, `f =ᶠ[l] g`, `R →+* S`.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Decorated {
    /// The operator itself, as TeX.
    pub base: &'static str,
    /// What is set above it, as TeX.
    pub sup: String,
    /// What is set under it, before the bracket's argument, as TeX.
    pub sub: String,
    /// An argument follows, closed by `]`.
    pub bracket: bool,
    /// Its precedence, and whether it groups to the right.
    pub prec: u32,
    pub right: bool,
}

/// One of Mathlib's decorated operators, as it is declared.
struct Declared {
    /// As Lean writes it, up to and including the `[` when it takes one.
    text: &'static str,
    base: &'static str,
    sup: &'static str,
    sub: &'static str,
    prec: u32,
    right: bool,
}

impl Declared {
    fn operator(&self) -> Decorated {
        Decorated {
            base: self.base,
            sup: self.sup.to_string(),
            sub: self.sub.to_string(),
            bracket: self.text.ends_with('['),
            prec: self.prec,
            right: self.right,
        }
    }
}

const fn deco(
    text: &'static str,
    base: &'static str,
    sup: &'static str,
    sub: &'static str,
    prec: u32,
    right: bool,
) -> Declared {
    Declared {
        text,
        base,
        sup,
        sub,
        prec,
        right,
    }
}

/// Mathlib's decorated operators, each at the precedence its declaration
/// gives it (read from Mathlib's sources, not remembered).
const DECORATED: &[Declared] = &[
    deco("→ₗ[", "\\to", "", "\\mathrm{l}", 25, true),
    deco("→ₛₗ[", "\\to", "", "\\mathrm{sl}", 25, true),
    deco("→ₗᵢ[", "\\to", "", "\\mathrm{li}", 25, true),
    deco("≃ₗᵢ[", "\\simeq", "", "\\mathrm{li}", 25, true),
    deco("→L[", "\\to", "", "\\mathrm{L}", 25, true),
    deco("→SL[", "\\to", "", "\\mathrm{SL}", 25, true),
    deco("→ₐ[", "\\to", "", "\\mathrm{a}", 25, true),
    deco("≃ₐ[", "\\simeq", "", "\\mathrm{a}", 50, false),
    deco("≃L[", "\\simeq", "", "\\mathrm{L}", 50, false),
    deco("≃ₗ[", "\\simeq", "", "\\mathrm{l}", 50, false),
    deco("≃ₛₗ[", "\\simeq", "", "\\mathrm{sl}", 50, false),
    deco("=ᶠ[", "=", "\\mathrm{f}", "", 50, false),
    deco("≤ᶠ[", "\\le", "\\mathrm{f}", "", 50, false),
    deco("=ᵐ[", "=", "\\mathrm{m}", "", 50, false),
    deco("≤ᵐ[", "\\le", "\\mathrm{m}", "", 50, false),
    deco("~[", "\\sim", "", "", 50, false),
    deco("⊗ₜ[", "\\otimes", "", "\\mathrm{t}", 100, false),
    deco("⊗[", "\\otimes", "", "", 100, false),
    deco("→+*", "\\to", "", "+*", 25, true),
    deco("→ₙ+*", "\\to", "", "\\mathrm{n}+*", 25, true),
    deco("→ₙ*", "\\to", "", "\\mathrm{n}*", 25, true),
    deco("→*₀", "\\to", "", "*0", 25, true),
    deco("→+", "\\to", "", "+", 25, true),
    deco("→*", "\\to", "", "*", 25, true),
    deco("→₀", "\\to", "", "0", 25, true),
    deco("→ᵇ", "\\to", "\\mathrm{b}", "", 25, true),
    deco("→o", "\\to", "", "\\mathrm{o}", 25, true),
    deco("→ₐ", "\\to", "", "\\mathrm{a}", 25, true),
    deco("≃+*", "\\simeq", "", "+*", 25, false),
    deco("≃+", "\\simeq", "", "+", 25, false),
    deco("≃*", "\\simeq", "", "*", 25, false),
    deco("≃o", "\\simeq", "", "\\mathrm{o}", 25, false),
    deco("≃ₜ", "\\simeq", "", "\\mathrm{t}", 25, false),
    deco("≃ₕ", "\\simeq", "", "\\mathrm{h}", 25, false),
    deco("≃ᵤ", "\\simeq", "", "\\mathrm{u}", 25, false),
    deco("≃ᵢ", "\\simeq", "", "\\mathrm{i}", 25, false),
    deco("≃ᵐ", "\\simeq", "\\mathrm{m}", "", 25, false),
    deco("↪o", "\\hookrightarrow", "", "\\mathrm{o}", 25, false),
    deco("⊗ₜ", "\\otimes", "", "\\mathrm{t}", 100, false),
    deco("+ᵥ", "+", "", "\\mathrm{v}", 65, false),
    deco("-ᵥ", "-", "", "\\mathrm{v}", 65, false),
    deco("≪ᵥ", "\\ll", "", "\\mathrm{v}", 50, false),
    deco("⟂ₘ", "\\perp", "", "\\mathrm{m}", 60, false),
    deco("∘ₗ", "\\circ", "", "\\mathrm{l}", 80, true),
    deco("∘L", "\\circ", "", "\\mathrm{L}", 80, true),
    deco("→.", "\\rightharpoonup", "", "", 25, true),
    deco("=O[", "= O", "", "", 100, false),
    deco("=o[", "= o", "", "", 100, false),
    deco("=Θ[", "= \\Theta", "", "", 100, false),
    deco("*ᵥ", "*", "", "\\mathrm{v}", 73, true),
    deco("⬝ᵥ", "\\cdot", "", "\\mathrm{v}", 72, false),
    deco("::ₘ", "::", "", "\\mathrm{m}", 67, true),
    deco("≪≫ₗ", "\\ll\\gg", "", "\\mathrm{l}", 80, false),
    deco("⊗ₖ", "\\otimes", "", "\\mathrm{k}", 100, false),
    deco("⊗ₘ", "\\otimes", "", "\\mathrm{m}", 100, false),
    deco("∘ₖ", "\\circ", "", "\\mathrm{k}", 100, false),
    deco("~ᵤ", "\\sim", "", "\\mathrm{u}", 50, false),
    deco("~ᵢ", "\\sim", "", "\\mathrm{i}", 0, false),
    deco("⥤ᵇ", "\\Rightarrow", "\\mathrm{b}", "", 26, true),
    deco("→ᵈ", "\\to", "\\mathrm{d}", "", 25, false),
    deco("≃ᵈ", "\\simeq", "\\mathrm{d}", "", 25, false),
];

/// The decorated operator at `i` and where it ends: the longest of those
/// declared, or one read by its shape where that reaches further (`→ᵇᵃ`,
/// past `→ᵇ`).
fn decorated(chars: &[char], i: usize) -> Option<(Decorated, usize)> {
    let fits = |d: &&Declared| {
        d.text
            .chars()
            .enumerate()
            .all(|(k, c)| chars.get(i + k) == Some(&c))
    };
    let declared = DECORATED
        .iter()
        .filter(fits)
        .max_by_key(|d| d.text.chars().count())
        .map(|d| (d.operator(), i + d.text.chars().count()));
    match (declared, arrow(chars, i)) {
        (Some(d), Some(a)) => Some(if a.1 > d.1 { a } else { d }),
        (d, a) => d.or(a),
    }
}

/// An arrow with marks no declaration here knows (`→⋆ₐ[`, `≃ᵃ[`), read
/// by its shape: the arrow, then lowered and raised letters, `⋆`, `+`
/// and `*`, and — before a bracket only — plain letters. Taken at the
/// precedence nearly all of Mathlib's arrows have; between types, where
/// these stand, a different one would set the same formula.
fn arrow(chars: &[char], i: usize) -> Option<(Decorated, usize)> {
    let base = match chars.get(i)? {
        '→' => "\\to",
        '≃' => "\\simeq",
        '↪' => "\\hookrightarrow",
        _ => return None,
    };
    // Letters gather into upright runs; signs are set as they are.
    struct Marks {
        tex: String,
        run: String,
    }
    impl Marks {
        fn letter(&mut self, l: &str) {
            self.run.push_str(l);
        }
        fn sign(&mut self, sign: &str) {
            self.end();
            self.tex.push_str(sign);
        }
        fn end(&mut self) -> String {
            if !self.run.is_empty() {
                self.tex.push_str(&format!("\\mathrm{{{}}}", self.run));
                self.run.clear();
            }
            self.tex.clone()
        }
    }
    let marks = || Marks {
        tex: String::new(),
        run: String::new(),
    };
    let (mut sup, mut sub) = (marks(), marks());
    let mut j = i + 1;
    let mut plain = false;
    while let Some(&c) = chars.get(j) {
        let digit = |l: &str| l.as_bytes()[0].is_ascii_alphabetic();
        if let Some(l) = lowered(c) {
            match digit(l) {
                true => sub.letter(l),
                false => sub.sign(l),
            }
        } else if let Some(r) = raised(c) {
            match digit(r) {
                true => sup.letter(r),
                false => sup.sign(r),
            }
        } else if c == '⋆' {
            sub.sign("\\star ");
        } else if c == '+' || c == '*' {
            sub.sign(&c.to_string());
        } else if c.is_ascii_alphabetic() {
            plain = true;
            sub.letter(&c.to_string());
        } else {
            break;
        }
        j += 1;
    }
    let bracket = chars.get(j) == Some(&'[');
    if j == i + 1 || (plain && !bracket) {
        return None;
    }
    Some((
        Decorated {
            base,
            sup: sup.end(),
            sub: sub.end(),
            bracket,
            prec: 25,
            right: base == "\\to",
        },
        j + usize::from(bracket),
    ))
}

/// Every plain symbol the reader knows. The longest that fits is taken.
pub(super) const SYMBOLS: &[&str] = &[
    // Brackets.
    "(", ")", "[", "]", "{", "}", "⟨", "⟩", "⌊", "⌋", "⌈", "⌉", "⟦", "⟧", "⁅", "⁆", "⟪", "⟫", "⦃",
    "⦄", "|", "‖", "![", "#[", // Punctuation.
    ",", ":", ":=", ";", "=>", "↦", "..", "//", "@", "·", "⋯", "∂", "?", // Binders.
    "∀", "∃", "∃!", "λ", "∑", "∏", "∑'", "∏'", "∫", "∫⁻", "⋃", "⋂", "⨆", "⨅", "∀ᶠ", "∃ᶠ", "∀ᵐ",
    "Σ", "Π", "⨁", "∑ᶠ", "∏ᶠ", // Prefixes.
    "¬", "↑", "⇑", "↥", "√", "#", "!", "⋃₀", "⋂₀", // Infixes.
    "↔", "<->", "→", "->", "⟶", "≅", "≌", "⥤", "∨", "\\/", "∧", "/\\", "×", "⊕", "⧸", "=", "≠",
    "!=", "==", "<", ">", "≤", "<=", "≥", ">=", "∈", "∉", "⊆", "⊂", "⊇", "⊃", "≈", "≡", "∣", "⋖",
    "⩿", "≺", "≼", "≪", "⟂", "∥", "~", "≃", "↪", "::", "++", "+", "-", "∪", "∩", "\\", "*", "/",
    "%", "⊔", "⊓", "•", "∘", "^", "^[", "×ˢ", "∆", "⊗", "≫", "⋙", "◁", "▷", "''", "⁻¹'", "⊣", "&&",
    "||", "×'", "⇨", "<|", "≪≫", "⊨", "⤳", // Matrices.
    "!![",
];

/// Lean's `isLetterLike`: the letters, other than ASCII's, a name may be
/// made of.
fn letter_like(c: char) -> bool {
    let u = c as u32;
    (0x3b1..=0x3c9).contains(&u) && c != 'λ'
        || (0x391..=0x3a9).contains(&u) && c != 'Π' && c != 'Σ'
        || (0x3ca..=0x3fb).contains(&u)
        || (0x1f00..=0x1ffe).contains(&u)
        || (0x2100..=0x214f).contains(&u)
        || (0x1d49c..=0x1d59f).contains(&u)
}

/// Lean's `isSubScriptAlnum`: `₀`…`₉`, `ₐ`…`ₜ`, `ᵢ`…`ᵪ`.
pub(super) fn subscript(c: char) -> bool {
    let u = c as u32;
    (0x2080..=0x2089).contains(&u)
        || (0x2090..=0x209c).contains(&u)
        || (0x1d62..=0x1d6a).contains(&u)
}

fn ident_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_' || letter_like(c)
}

fn ident_rest(c: char) -> bool {
    ident_start(c) || c.is_ascii_digit() || matches!(c, '\'' | '!' | '?') || subscript(c)
}

/// Symbols that stand where a name does: read as names.
fn atom_symbol(c: char) -> bool {
    matches!(c, '∅' | '⊤' | '⊥' | '∞' | '𝟙' | '𝟭' | '𝟘' | '∠')
}

/// The plain letter or digit a raised character stands for, `None` when
/// it is not one a term is raised by.
pub(super) fn raised(c: char) -> Option<&'static str> {
    Some(match c {
        '⁰' => "0",
        '¹' => "1",
        '²' => "2",
        '³' => "3",
        '⁴' => "4",
        '⁵' => "5",
        '⁶' => "6",
        '⁷' => "7",
        '⁸' => "8",
        '⁹' => "9",
        '⁺' => "+",
        '⁻' => "-",
        '⁼' => "=",
        'ᵃ' => "a",
        'ᵇ' => "b",
        'ᶜ' => "c",
        'ᵈ' => "d",
        'ᵉ' => "e",
        'ᶠ' => "f",
        'ᵍ' => "g",
        'ʰ' => "h",
        'ⁱ' => "i",
        'ʲ' => "j",
        'ᵏ' => "k",
        'ˡ' => "l",
        'ᵐ' => "m",
        'ⁿ' => "n",
        'ᵒ' => "o",
        'ᵖ' => "p",
        'ʳ' => "r",
        'ˢ' => "s",
        'ᵗ' => "t",
        'ᵘ' => "u",
        'ᵛ' => "v",
        'ʷ' => "w",
        'ˣ' => "x",
        'ʸ' => "y",
        'ᶻ' => "z",
        'ᴬ' => "A",
        'ᴮ' => "B",
        'ᴰ' => "D",
        'ᴱ' => "E",
        'ᴳ' => "G",
        'ᴴ' => "H",
        'ᴵ' => "I",
        'ᴶ' => "J",
        'ᴷ' => "K",
        'ᴸ' => "L",
        'ᴹ' => "M",
        'ᴺ' => "N",
        'ᴼ' => "O",
        'ᴾ' => "P",
        'ᴿ' => "R",
        'ᵀ' => "T",
        'ᵁ' => "U",
        'ⱽ' => "V",
        'ᵂ' => "W",
        _ => return None,
    })
}

/// The plain letter or digit a lowered character stands for.
pub(super) fn lowered(c: char) -> Option<&'static str> {
    Some(match c {
        '₀' => "0",
        '₁' => "1",
        '₂' => "2",
        '₃' => "3",
        '₄' => "4",
        '₅' => "5",
        '₆' => "6",
        '₇' => "7",
        '₈' => "8",
        '₉' => "9",
        '₊' => "+",
        '₋' => "-",
        'ₐ' => "a",
        'ₑ' => "e",
        'ₕ' => "h",
        'ᵢ' => "i",
        'ⱼ' => "j",
        'ₖ' => "k",
        'ₗ' => "l",
        'ₘ' => "m",
        'ₙ' => "n",
        'ₒ' => "o",
        'ₚ' => "p",
        'ᵣ' => "r",
        'ₛ' => "s",
        'ₜ' => "t",
        'ᵤ' => "u",
        'ᵥ' => "v",
        'ₓ' => "x",
        _ => return None,
    })
}

/// A run of raised characters as the TeX of what a term is raised to:
/// digits and signs as they are, letters upright, and Mathlib's own marks
/// by what they mean (`ˣ` the units, `ᘁ` the dual).
fn raised_run(run: &str) -> Option<String> {
    Some(match run {
        "ˣ" => "\\times".to_string(),
        "ᘁ" => "\\vee".to_string(),
        "ᗮ" => "\\perp".to_string(),
        "†" => "\\dagger".to_string(),
        "⋆" => "\\star".to_string(),
        "′" => "\\prime".to_string(),
        "ᵀ" => "\\mathsf{T}".to_string(),
        "ᴴ" => "\\mathsf{H}".to_string(),
        "ᶜ" => "\\mathsf{c}".to_string(),
        _ => {
            let mut plain = String::new();
            for c in run.chars() {
                plain.push_str(raised(c)?);
            }
            if plain.chars().all(|c| c.is_ascii_alphabetic()) {
                format!("\\mathrm{{{plain}}}")
            } else if plain.chars().all(|c| !c.is_ascii_alphabetic()) {
                plain
            } else {
                // Letters and digits mixed (`⁺ᵐ`): each kind in its face.
                plain
                    .chars()
                    .map(|c| match c.is_ascii_alphabetic() {
                        true => format!("\\mathrm{{{c}}}"),
                        false => c.to_string(),
                    })
                    .collect()
            }
        }
    })
}

/// A postfix mark outside the raised letters that Mathlib writes straight
/// after a term.
fn postfix_mark(c: char) -> bool {
    matches!(c, 'ᘁ' | 'ᗮ' | '†' | '⋆' | '′')
}

/// Whether a term can have just ended at `tok`: what a raised mark, a
/// lowered one or a `.field` attaches to.
fn ends_term(tok: &Tok) -> bool {
    match tok {
        Tok::Ident(_) | Tok::Num(_) | Tok::Str(_) | Tok::Sup(_) | Tok::Sub(_) | Tok::Field(_) => {
            true
        }
        Tok::Sym(s) => matches!(
            *s,
            ")" | "]" | "}" | "⟩" | "⌋" | "⌉" | "⟧" | "⁆" | "⟫" | "|" | "‖" | "⋯"
        ),
        Tok::Deco(_) => false,
    }
}

/// `src` as tokens, or `None` where a character is not Lean's as known
/// here. Comments are skipped.
pub(super) fn lex(src: &str) -> Option<Vec<Token>> {
    let chars: Vec<char> = src.chars().collect();
    let mut out: Vec<Token> = Vec::new();
    let mut i = 0;
    let mut space = true;
    let starts = |i: usize, s: &str| {
        s.chars()
            .enumerate()
            .all(|(k, c)| chars.get(i + k) == Some(&c))
    };
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            space = true;
            i += 1;
            continue;
        }
        // Comments: to the line's end, or a block that may hold blocks.
        if starts(i, "--") {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            space = true;
            continue;
        }
        if starts(i, "/-") {
            let mut depth = 0usize;
            while i < chars.len() {
                if starts(i, "/-") {
                    depth += 1;
                    i += 2;
                } else if starts(i, "-/") {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            space = true;
            continue;
        }
        let attached = !space && out.last().is_some_and(|t| ends_term(&t.tok));
        let start = i;
        let tok = if c.is_ascii_digit() {
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            if chars.get(i) == Some(&'.') && chars.get(i + 1).is_some_and(char::is_ascii_digit) {
                i += 1;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
            }
            if matches!(chars.get(i), Some('e' | 'E')) {
                let sign = usize::from(matches!(chars.get(i + 1), Some('+' | '-')));
                if chars.get(i + 1 + sign).is_some_and(char::is_ascii_digit) {
                    i += 1 + sign;
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            Tok::Num(chars[start..i].iter().collect())
        } else if c == '"' {
            i += 1;
            while i < chars.len() && chars[i] != '"' {
                i += if chars[i] == '\\' { 2 } else { 1 };
            }
            i = (i + 1).min(chars.len());
            Tok::Str(chars[start..i].iter().collect())
        } else if c == '.' && !starts(i, "..") && attached {
            // `.name`, `.1`: what the term before it is asked for.
            i += 1;
            let from = i;
            if chars.get(i).is_some_and(char::is_ascii_digit) {
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
            } else {
                i = name_end(&chars, i)?;
            }
            if i == from {
                return None;
            }
            Tok::Field(chars[from..i].iter().collect())
        } else if c == '.' && !attached && chars.get(i + 1).is_some_and(|&n| ident_start(n)) {
            // `.comap φ F`: a name whose namespace the type it is
            // wanted at supplies.
            i = name_end(&chars, i + 1)?;
            Tok::Ident(chars[start + 1..i].iter().collect())
        } else if c == '@'
            && chars
                .get(i + 1)
                .is_some_and(|&n| ident_start(n) || n == '«')
        {
            i = name_end(&chars, i + 1)?;
            Tok::Ident(chars[start..i].iter().collect())
        } else if ident_start(c) || c == '«' {
            i = name_end(&chars, i)?;
            let mut name: String = chars[start..i].iter().collect();
            // Names that carry a sign: `ℝ≥0∞`, `ℝ≥0`, `ℕ+`, `Type*`.
            if name == "ℝ" && starts(i, "≥0∞") {
                name.push_str("≥0∞");
                i += 3;
            } else if name == "ℝ" && starts(i, "≥0") {
                name.push_str("≥0");
                i += 2;
            } else if name == "ℕ"
                && starts(i, "+")
                && chars
                    .get(i + 1)
                    .is_none_or(|n| n.is_whitespace() || matches!(n, ')' | ',' | ']' | '}'))
            {
                name.push('+');
                i += 1;
            } else if matches!(name.as_str(), "Type" | "Sort") && starts(i, "*") {
                name.push('*');
                i += 1;
            }
            // The universes a name is given: no part of its mathematics.
            if starts(i, ".{") {
                while i < chars.len() && chars[i] != '}' {
                    i += 1;
                }
                i = (i + 1).min(chars.len());
            }
            match name.as_str() {
                // `r on f`: an operator spelt as a word.
                "on" => Tok::Sym("on"),
                _ => Tok::Ident(name),
            }
        } else if atom_symbol(c) {
            i += 1;
            Tok::Ident(c.to_string())
        } else if c == '\'' && chars.get(i + 2) == Some(&'\'') && chars.get(i + 1) != Some(&'\'') {
            // A character: `'a'`.
            i += 3;
            Tok::Str(chars[start..i].iter().collect())
        } else if let Some((operator, end)) = decorated(&chars, i) {
            i = end;
            Tok::Deco(operator)
        } else if let Some(sym) = SYMBOLS
            .iter()
            .filter(|s| starts(i, s))
            .max_by_key(|s| s.chars().count())
            // A raised mark straight after a term is the term's, not the
            // start of an operator: `x⁻¹'` is rare, `f⁻¹ '' s` is not.
            .filter(|s| !(attached && raised(c).is_some() && **s != "⁻¹'"))
            // `||` is "or" only with blanks round it: `||a| - |b||` is
            // an absolute value of absolute values.
            .filter(|s| {
                **s != "||" || (space && chars.get(i + 2).is_none_or(|n| n.is_whitespace()))
            })
            .or(SYMBOLS.iter().find(|s| **s == "|" && c == '|'))
        {
            i += sym.chars().count();
            Tok::Sym(sym)
        } else if attached && (raised(c).is_some() || postfix_mark(c)) {
            while i < chars.len() && (raised(chars[i]).is_some() || postfix_mark(chars[i])) {
                i += 1;
            }
            let run: String = chars[start..i].iter().collect();
            Tok::Sup(raised_run(&run)?)
        } else if attached && lowered(c).is_some() {
            let mut plain = String::new();
            while let Some(l) = chars.get(i).and_then(|&c| lowered(c)) {
                plain.push_str(l);
                i += 1;
            }
            Tok::Sub(match plain.chars().all(|c| c.is_ascii_alphabetic()) {
                true => format!("\\mathrm{{{plain}}}"),
                false => plain,
            })
        } else {
            return None;
        };
        if let Some(last) = out.last_mut() {
            last.space_after = space;
        }
        out.push(Token {
            tok,
            space_before: space,
            space_after: true,
        });
        space = false;
    }
    Some(out)
}

/// Where the name starting at `i` ends: its parts joined by dots, each a
/// run of name characters or a `«quoted»` one, then the `✝` of a name out
/// of reach with its count.
fn name_end(chars: &[char], mut i: usize) -> Option<usize> {
    loop {
        if chars.get(i) == Some(&'«') {
            while i < chars.len() && chars[i] != '»' {
                i += 1;
            }
            if i == chars.len() {
                return None;
            }
            i += 1;
        } else {
            if !chars.get(i).is_some_and(|&c| ident_start(c)) {
                return None;
            }
            while i < chars.len() && ident_rest(chars[i]) {
                i += 1;
            }
        }
        if chars.get(i) == Some(&'✝') {
            i += 1;
            while chars
                .get(i)
                .is_some_and(|&c| raised(c).is_some_and(|d| d.as_bytes()[0].is_ascii_digit()))
            {
                i += 1;
            }
        }
        // On to the next part, when a dot leads to one.
        match (chars.get(i), chars.get(i + 1)) {
            (Some('.'), Some(&n)) if ident_start(n) || n == '«' => i += 1,
            _ => return Some(i),
        }
    }
}
