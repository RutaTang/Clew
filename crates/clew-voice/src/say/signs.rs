//! Signs said as words: `len >= 128` is "len greater than or equal to 128",
//! in the language of the sentence it is in.
//!
//! No voice says a sign by itself, in any language: `-1` is heard as "one",
//! and `len != 0` as "len zero". So each is told from what it is written as
//! — in a name in code ([`Code`]), or in a sentence ([`in_text`]) — and held
//! in the text as one character ([`Sign::mark`]) until the language of its
//! sentence is known, and it is put into words of that ([`worded`]).
//!
//! What only looks like one is not one: the brackets of a type
//! (`Vec<u8>`), a tag or a closure, an arrow, a command's option (`-l`) or
//! its output (`ls > list`), a way through menus (File > Open).

use super::{CODE_CLOSE, CODE_OPEN, is_cjk, mark};

/// A sign that is said.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Sign {
    Greater,
    Less,
    GreaterEqual,
    LessEqual,
    NotEqual,
    Equal,
    Plus,
    /// Between two things.
    Minus,
    /// Before a number.
    Negative,
    Not,
    And,
    Or,
}

/// Every one, in the order of a [`Row`].
const ALL: [Sign; 12] = [
    Sign::Greater,
    Sign::Less,
    Sign::GreaterEqual,
    Sign::LessEqual,
    Sign::NotEqual,
    Sign::Equal,
    Sign::Plus,
    Sign::Minus,
    Sign::Negative,
    Sign::Not,
    Sign::And,
    Sign::Or,
];

/// The character the first of [`ALL`] is held as; the others follow it. Of
/// Unicode's private use, as the marks of a name in code are.
const FIRST: u32 = 0xE010;

impl Sign {
    /// The character it is held as until it is put into words.
    pub(super) fn mark(self) -> char {
        char::from_u32(FIRST + self as u32).unwrap_or(' ')
    }

    /// The sign `c` holds.
    pub(super) fn of(c: char) -> Option<Sign> {
        let place = (c as u32).checked_sub(FIRST)?;
        ALL.get(place as usize).copied()
    }

    /// Whether what it is between ends where it stands: not so of one that
    /// is within a side of another (`len > n - 1`).
    fn parts(self) -> bool {
        !matches!(self, Sign::Plus | Sign::Minus | Sign::Negative | Sign::Not)
    }
}

/// Signs of more than one character, and those of one that are nothing else:
/// the longer before what it begins with.
const WRITTEN: &[(&str, Sign)] = &[
    ("===", Sign::Equal),
    ("!==", Sign::NotEqual),
    ("==", Sign::Equal),
    ("!=", Sign::NotEqual),
    ("<=", Sign::LessEqual),
    (">=", Sign::GreaterEqual),
    ("≥", Sign::GreaterEqual),
    ("≤", Sign::LessEqual),
    ("≠", Sign::NotEqual),
];

/// Arrows, shifts and the like, which hold signs but are none.
const ARROWS: &[&str] = &[
    "==>", "<==", "<=>", "<<<", "<<=", ">>=", "-->", "<--", "->", "=>", "<-", "<<", ">>", "|>",
    "<|",
];

/// Words of code after which a value comes: `return -1`, `if n > 0`.
const BEFORE_A_VALUE: &[&str] = &[
    "and", "as", "assert", "by", "case", "default", "div", "elif", "else", "having", "if", "in",
    "is", "let", "mod", "not", "on", "or", "return", "returns", "then", "to", "unless", "until",
    "when", "where", "while", "xor", "yield",
];

/// Whether `text` begins with `sign`.
fn begins(text: &[char], sign: &str) -> bool {
    let mut at = text.iter();
    sign.chars().all(|c| at.next() == Some(&c))
}

/// What is beside a place in a text, where a sign may stand.
struct Beside {
    /// The characters right before and after it.
    prev: Option<char>,
    next: Option<char>,
    /// The nearest ones that are no spaces.
    before: Option<char>,
    after: Option<char>,
    /// Whether a number comes after it, and right after it.
    number: bool,
    number_next: bool,
}

impl Beside {
    /// Of the `used` characters of `text` at `i`.
    fn of(text: &[char], i: usize, used: usize) -> Beside {
        let rest = &text[i + used..];
        let spaces = rest.iter().take_while(|c| c.is_whitespace()).count();
        let number = |from: &[char]| {
            let from = from.strip_prefix(&['-']).unwrap_or(from);
            let from = from.strip_prefix(&['.']).unwrap_or(from);
            from.first().is_some_and(char::is_ascii_digit)
        };
        Beside {
            prev: i.checked_sub(1).map(|p| text[p]),
            next: rest.first().copied(),
            before: text[..i].iter().rfind(|c| !c.is_whitespace()).copied(),
            after: rest.get(spaces).copied(),
            number: number(&rest[spaces..]),
            number_next: number(rest),
        }
    }

    /// Something on both sides, a space before each.
    fn spaced(&self) -> bool {
        let space = |c: Option<char>| c.is_some_and(char::is_whitespace);
        self.within() && space(self.prev) && space(self.next)
    }

    /// Something on both sides.
    fn within(&self) -> bool {
        self.before.is_some() && self.after.is_some()
    }

    /// Nothing on either side.
    fn alone(&self) -> bool {
        self.before.is_none() && self.after.is_none()
    }

    /// Something written against it on both sides that may be a value.
    fn tight(&self) -> bool {
        let value = |c: char| c.is_alphanumeric() || matches!(c, '_' | '"' | '\'');
        self.prev
            .is_some_and(|c| value(c) || matches!(c, ')' | ']'))
            && (self.next.is_some_and(|c| value(c) || c == '(') || self.number_next)
    }
}

/// Whether the `-` at `i` is that of a number's power of ten (1e-5).
fn of_a_power(text: &[char], i: usize) -> bool {
    i >= 2
        && matches!(text[i - 1], 'e' | 'E')
        && text[i - 2].is_ascii_digit()
        && text.get(i + 1).is_some_and(char::is_ascii_digit)
}

/// A piece of code, whose signs are told one by one.
pub(super) struct Code<'t> {
    text: &'t [char],
    /// Which of its characters are brackets of a type or a tag.
    brackets: Vec<bool>,
}

impl<'t> Code<'t> {
    pub(super) fn new(text: &'t [char]) -> Code<'t> {
        let mut brackets = vec![false; text.len()];
        let mut open = Vec::new();
        for (i, &c) in text.iter().enumerate() {
            let prev = i.checked_sub(1).map(|p| text[p]);
            let next = text.get(i + 1).copied();
            match c {
                '<' if next.is_some_and(|n| {
                    n.is_alphabetic()
                        || "_&[(/'?*\">".contains(n)
                        || (n.is_ascii_digit() && prev.is_some_and(char::is_alphanumeric))
                }) =>
                {
                    open.push(i);
                }
                '>' if !matches!(prev, Some('-' | '=')) && next != Some('=') => {
                    if let Some(from) = open.pop() {
                        brackets[from] = true;
                        brackets[i] = true;
                    }
                }
                // No type goes on past these: `a<b && c>d`.
                ';' => open.clear(),
                '&' | '|' if next == Some(c) => open.clear(),
                _ => {}
            }
        }
        Code { text, brackets }
    }

    /// The characters of an arrow at `i`.
    pub(super) fn arrow(&self, i: usize) -> Option<usize> {
        let rest = &self.text[i..];
        let arrow = ARROWS.iter().find(|arrow| begins(rest, arrow))?;
        // `x<-1` is no arrow.
        let number = *arrow == "<-" && rest.get(2).is_some_and(char::is_ascii_digit);
        (!number).then(|| arrow.chars().count())
    }

    /// The sign at `i`, and how many characters it is.
    pub(super) fn sign(&self, i: usize) -> Option<(Sign, usize)> {
        let text = self.text;
        if self.brackets[i] {
            return None;
        }
        if let Some((written, sign)) = WRITTEN.iter().find(|(w, _)| begins(&text[i..], w)) {
            return Some((*sign, written.chars().count()));
        }
        let c = text[i];
        let one = Beside::of(text, i, 1);
        let sign = match c {
            '<' | '>' => {
                let sign = if c == '<' { Sign::Less } else { Sign::Greater };
                // `> 128`, with what it is asked of in the words before it.
                let of_what = one.before.is_none() && (one.number || one.next == Some(' '));
                let apart = one.prev == Some(' ') && (one.number || one.next == Some(' '));
                let close = one.tight() || (one.number && one.prev.is_some_and(is_value_end));
                let is = one.alone()
                    || (one.after.is_some()
                        && (of_what || close || (apart && (one.number || self.compares(i)))));
                is.then_some(sign)
            }
            '&' | '|' if one.next == Some(c) => {
                let two = Beside::of(text, i, 2);
                // `&&str`, and a closure's `||`.
                let between = two.within()
                    && !two.before.is_some_and(|b| "(,=:<[{".contains(b))
                    && self.word_before(i) != "move";
                let sign = if c == '&' { Sign::And } else { Sign::Or };
                return (between || two.alone()).then_some((sign, 2));
            }
            // Not of a range (0..=9).
            '=' => (one.alone() || (one.within() && one.prev != Some('.'))).then_some(Sign::Equal),
            '+' if one.next == Some('+') || one.prev == Some('+') => None,
            '+' => {
                let adds = one.spaced() || one.tight() || (one.next == Some('=') && one.within());
                (one.alone() || adds).then_some(Sign::Plus)
            }
            '-' | '−' => self.minus(i, &one),
            '!' => {
                let of = one
                    .next
                    .is_some_and(|n| n.is_alphanumeric() || n == '_' || n == '(');
                let begins_one = one.prev.is_none_or(|p| p == ' ' || "(&|=,[{".contains(p));
                (of && begins_one && !begins(&text[i..], "!important")).then_some(Sign::Not)
            }
            _ => None,
        };
        sign.map(|sign| (sign, 1))
    }

    /// What the `-` at `i` is: of a number, of a sum, or neither (a name's
    /// hyphen, an option's).
    fn minus(&self, i: usize, one: &Beside) -> Option<Sign> {
        if one.alone() {
            return Some(Sign::Minus);
        }
        // Nor is one against a bracket (`<day>-<hour>`).
        let bracket = |at: Option<usize>| at.is_some_and(|at| self.brackets.get(at) == Some(&true));
        if one.next == Some('-')
            || one.prev == Some('-')
            || one.after.is_none()
            || bracket(i.checked_sub(1))
            || bracket(Some(i + 1))
        {
            return None;
        }
        if of_a_power(self.text, i) {
            return Some(Sign::Negative);
        }
        let Some(before) = one.before else {
            return one.number_next.then_some(Sign::Negative);
        };
        if one.spaced() || one.next == Some('=') {
            return Some(Sign::Minus);
        }
        let after_a_sign = "=<>+*/%,?&|".contains(before);
        let asked_for = after_a_sign || BEFORE_A_VALUE.contains(&self.word_before(i).as_str());
        if one.prev == Some(' ') {
            return asked_for.then_some(Sign::Negative);
        }
        // `n-1`, `len()-1`; not `utf-8`.
        let letter = before.is_ascii_lowercase()
            && i.checked_sub(2)
                .is_none_or(|p| !(self.text[p].is_alphanumeric() || "_.-".contains(self.text[p])));
        if one.number_next && (matches!(before, ')' | ']') || letter) {
            return Some(Sign::Minus);
        }
        let of_a_call = before == '(' && i >= 2 && self.text[i - 2].is_alphanumeric();
        let opens = one.number_next && "([{:".contains(before);
        (after_a_sign || opens || of_a_call).then_some(Sign::Negative)
    }

    /// The word of letters that ends before `i`, and any spaces there.
    fn word_before(&self, i: usize) -> String {
        let to = self.text[..i]
            .iter()
            .rposition(|c| !c.is_whitespace())
            .map_or(0, |last| last + 1);
        let from = self.text[..to]
            .iter()
            .rposition(|c| !c.is_alphanumeric())
            .map_or(0, |last| last + 1);
        self.text[from..to]
            .iter()
            .collect::<String>()
            .to_lowercase()
    }

    /// Whether the `<` or `>` at `i`, with spaces around it, compares two
    /// things, rather than sends what a command says to a file: two words
    /// side by side before it (`cat notes > copy`) are a command.
    fn compares(&self, i: usize) -> bool {
        let before: String = self.text[..i].iter().collect();
        let mut words = before.split_whitespace().rev();
        let Some(word) = words.nth(1) else {
            return true;
        };
        let plain = |c: char| c.is_alphanumeric() || "_./-".contains(c);
        !(word.chars().all(plain) && word.chars().any(char::is_alphanumeric))
            || BEFORE_A_VALUE.contains(&word.to_lowercase().as_str())
    }
}

/// Whether a value may end with `c`.
fn is_value_end(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | ')' | ']' | '"' | '\'')
}

/// The sign at `i` of a sentence, and how many characters it is. Fewer are
/// told there than in code: `>` is also a step through menus, and `-` a dash.
pub(super) fn in_text(text: &[char], i: usize) -> Option<(Sign, usize)> {
    let c = text[i];
    if !"<>=!≥≤≠+-−".contains(c) {
        return None;
    }
    let rest = &text[i..];
    let of_an_arrow = |c: Option<char>| c.is_some_and(|c| "<>=-!|".contains(c));
    if let Some((written, sign)) = WRITTEN.iter().find(|(w, _)| begins(rest, w)) {
        let used = written.chars().count();
        let at = Beside::of(text, i, used);
        let whole = !of_an_arrow(at.prev) && (!of_an_arrow(at.next) || at.number_next);
        return (whole && at.after.is_some()).then_some((*sign, used));
    }
    let at = Beside::of(text, i, 1);
    let sign = match c {
        '<' | '>' => {
            let whole = !of_an_arrow(at.prev) && (!of_an_arrow(at.next) || at.number_next);
            // Of a number, or between two names in code.
            let between = at.spaced() && at.before == Some('`') && at.after == Some('`');
            let sign = if c == '<' { Sign::Less } else { Sign::Greater };
            let of_a_tag = c == '>' && closes_a_tag(&text[..i]);
            (whole && !of_a_tag && (at.number || between)).then_some(sign)
        }
        '=' => {
            let whole = !of_an_arrow(at.prev) && (!of_an_arrow(at.next) || at.number_next);
            (whole && (at.spaced() || at.tight())).then_some(Sign::Equal)
        }
        '+' => {
            let digits = at.prev.is_some_and(|p| p.is_ascii_digit()) && at.number_next;
            (at.spaced() || digits).then_some(Sign::Plus)
        }
        '−' if at.spaced() => Some(Sign::Minus),
        '-' | '−' if of_a_power(text, i) => Some(Sign::Negative),
        '-' | '−' if at.number_next && at.next != Some('-') => {
            let of_it = match at.prev {
                None => true,
                // Of two numbers with a word of theirs (3月-5月), a range.
                Some(p) if is_cjk(p) => !(i >= 2 && text[i - 2].is_numeric()),
                Some(p) => !p.is_alphanumeric() && !"%-)]/°".contains(p),
            };
            of_it.then_some(Sign::Negative)
        }
        _ => None,
    };
    sign.map(|sign| (sign, 1))
}

/// Whether a `>` after `before` is the end of a tag (`<sup>`).
fn closes_a_tag(before: &[char]) -> bool {
    let open = before.iter().rposition(|c| matches!(c, '<' | '>'));
    open.is_some_and(|i| {
        before[i] == '<'
            && before
                .get(i + 1)
                .is_some_and(|c| c.is_alphabetic() || *c == '/')
    })
}

/// `text`, its signs in words of `lang`. Its names in code are still marked,
/// as a sign in one is between what is in it.
pub(super) fn worded(text: &str, lang: &str) -> String {
    if !text.chars().any(|c| Sign::of(c).is_some()) {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let words = words_of(lang);
    let mut out = String::new();
    // Words to come once what they are said of is, and where that ends.
    let mut later: Option<(usize, &str)> = None;
    let mut in_code = false;
    // Whether something is before a sign that it can be said of.
    let mut something = false;
    let mut apart = false;
    let space = |out: &mut String| {
        if !out.is_empty() && !out.ends_with([' ', CODE_OPEN]) {
            out.push(' ');
        }
    };
    let put = |out: &mut String, words: &str| {
        space(out);
        out.push_str(words.trim());
    };
    for (i, &c) in chars.iter().enumerate() {
        if let Some((_, words)) = later.take_if(|(end, _)| *end == i) {
            put(&mut out, words);
            apart = true;
        }
        if let Some(sign) = Sign::of(c) {
            match words[sign as usize].split_once("{b}") {
                None => put(&mut out, words[sign as usize]),
                Some((between, after)) => {
                    if something {
                        put(&mut out, between);
                    }
                    later = Some((side_end(&chars, i + 1, in_code), after));
                }
            }
            apart = true;
            something = false;
            continue;
        }
        if let Some(opens) = mark(c) {
            in_code = opens;
            something &= !opens;
        } else {
            if apart && (c.is_alphanumeric() || "\"'(`".contains(c)) {
                space(&mut out);
                apart = false;
            } else if c == ' ' {
                apart = false;
                space(&mut out);
                continue;
            }
            something = c.is_alphanumeric() || (something && !c.is_control());
        }
        out.push(c);
    }
    if let Some((_, words)) = later {
        put(&mut out, words);
    }
    out
}

/// Where what follows a sign, from `from`, ends: in a name in code, with it
/// or at the next sign that parts two things; else after the next word, or
/// the next name in code.
fn side_end(text: &[char], from: usize, in_code: bool) -> usize {
    let mut i = from;
    if in_code {
        while i < text.len() && text[i] != CODE_CLOSE && !Sign::of(text[i]).is_some_and(Sign::parts)
        {
            i += 1;
        }
        // The space before that sign is not of it.
        while i > from && text[i - 1] == ' ' {
            i -= 1;
        }
        return i;
    }
    while i < text.len() && (text[i] == ' ' || Sign::of(text[i]).is_some()) {
        i += 1;
    }
    if text.get(i) == Some(&CODE_OPEN) {
        let close = text[i..].iter().position(|c| *c == CODE_CLOSE);
        return close.map_or(text.len(), |n| i + n + 1);
    }
    while i < text.len() {
        let c = text[i];
        let inner = matches!(c, '.' | ',') && text.get(i + 1).is_some_and(|n| n.is_alphanumeric());
        if is_cjk(c) || !(c.is_alphanumeric() || inner || "%_°".contains(c)) {
            break;
        }
        i += 1;
    }
    i
}

/// What stands for a minus before a number, in `lang`: no voice says `-`.
pub(super) fn negative(lang: &str) -> &'static str {
    words_of(lang)[Sign::Negative as usize]
}

/// How each of [`ALL`] is said in one language: between the two things it is
/// of, or, with `{b}` for the second of them, around that one.
type Row = [&'static str; 12];

/// The row of `lang`, or of English.
fn words_of(lang: &str) -> &'static Row {
    let row = WORDS.iter().find(|(code, _)| *code == lang);
    &row.unwrap_or(&WORDS[0]).1
}

/// The signs in every language a voice here speaks.
#[rustfmt::skip]
const WORDS: [(&str, Row); 32] = [
    ("en", [
        "greater than", "less than", "greater than or equal to", "less than or equal to",
        "not equal to", "equals", "plus", "minus", "minus", "not", "and", "or",
    ]),
    ("zh", [
        "大于", "小于", "大于等于", "小于等于",
        "不等于", "等于", "加", "减", "负", "非", "且", "或",
    ]),
    ("ja", [
        "大なり", "小なり", "大なりイコール", "小なりイコール",
        "ノットイコール", "イコール", "プラス", "マイナス", "マイナス", "ノット", "かつ", "または",
    ]),
    ("ko", [
        "값이 {b} 초과", "값이 {b} 미만", "값이 {b} 이상", "값이 {b} 이하",
        "값이 {b} 아님", "이퀄", "더하기", "빼기", "마이너스", "낫", "그리고", "또는",
    ]),
    ("fr", [
        "supérieur à", "inférieur à", "supérieur ou égal à", "inférieur ou égal à",
        "différent de", "égale", "plus", "moins", "moins", "non", "et", "ou",
    ]),
    ("ar", [
        "أكبر من", "أصغر من", "أكبر من أو يساوي", "أصغر من أو يساوي",
        "لا يساوي", "يساوي", "زائد", "ناقص", "سالب", "ليس", "و", "أو",
    ]),
    ("bg", [
        "по-голямо от", "по-малко от", "по-голямо или равно на", "по-малко или равно на",
        "различно от", "равно на", "плюс", "минус", "минус", "не", "и", "или",
    ]),
    ("cs", [
        "větší než", "menší než", "větší nebo rovno", "menší nebo rovno",
        "nerovná se", "rovná se", "plus", "minus", "minus", "ne", "a", "nebo",
    ]),
    ("da", [
        "større end", "mindre end", "større end eller lig med", "mindre end eller lig med",
        "forskellig fra", "lig med", "plus", "minus", "minus", "ikke", "og", "eller",
    ]),
    ("de", [
        "größer als", "kleiner als", "größer oder gleich", "kleiner oder gleich",
        "ungleich", "gleich", "plus", "minus", "minus", "nicht", "und", "oder",
    ]),
    ("el", [
        "μεγαλύτερο από", "μικρότερο από", "μεγαλύτερο ή ίσο με", "μικρότερο ή ίσο με",
        "διαφορετικό από", "ίσον", "συν", "μείον", "μείον", "όχι", "και", "ή",
    ]),
    ("es", [
        "mayor que", "menor que", "mayor o igual que", "menor o igual que",
        "distinto de", "igual a", "más", "menos", "menos", "no", "y", "o",
    ]),
    ("et", [
        "suurem kui", "väiksem kui", "suurem või võrdne kui", "väiksem või võrdne kui",
        "ei võrdu", "võrdub", "pluss", "miinus", "miinus", "mitte", "ja", "või",
    ]),
    ("fi", [
        "suurempi kuin", "pienempi kuin", "suurempi tai yhtä suuri kuin",
        "pienempi tai yhtä suuri kuin",
        "eri suuri kuin", "yhtä suuri kuin", "plus", "miinus", "miinus", "ei", "ja", "tai",
    ]),
    ("hi", [
        "{b} से बड़ा", "{b} से छोटा", "{b} से बड़ा या बराबर", "{b} से छोटा या बराबर",
        "{b} के बराबर नहीं", "बराबर", "प्लस", "माइनस", "माइनस", "नॉट", "और", "या",
    ]),
    ("hr", [
        "veće od", "manje od", "veće ili jednako", "manje ili jednako",
        "različito od", "jednako", "plus", "minus", "minus", "ne", "i", "ili",
    ]),
    ("hu", [
        "nagyobb, mint", "kisebb, mint", "nagyobb vagy egyenlő, mint",
        "kisebb vagy egyenlő, mint",
        "nem egyenlő", "egyenlő", "plusz", "mínusz", "mínusz", "nem", "és", "vagy",
    ]),
    ("id", [
        "lebih besar dari", "lebih kecil dari", "lebih besar dari atau sama dengan",
        "lebih kecil dari atau sama dengan",
        "tidak sama dengan", "sama dengan", "tambah", "kurang", "minus", "bukan", "dan", "atau",
    ]),
    ("it", [
        "maggiore di", "minore di", "maggiore o uguale a", "minore o uguale a",
        "diverso da", "uguale a", "più", "meno", "meno", "non", "e", "o",
    ]),
    ("lt", [
        "daugiau už", "mažiau už", "daugiau arba lygu", "mažiau arba lygu",
        "nelygu", "lygu", "plius", "minus", "minus", "ne", "ir", "arba",
    ]),
    ("lv", [
        "lielāks par", "mazāks par", "lielāks vai vienāds ar", "mazāks vai vienāds ar",
        "nav vienāds ar", "vienāds ar", "plus", "mīnus", "mīnus", "ne", "un", "vai",
    ]),
    ("nl", [
        "groter dan", "kleiner dan", "groter dan of gelijk aan", "kleiner dan of gelijk aan",
        "niet gelijk aan", "gelijk aan", "plus", "min", "min", "niet", "en", "of",
    ]),
    ("pl", [
        "większe niż", "mniejsze niż", "większe lub równe", "mniejsze lub równe",
        "różne od", "równa się", "plus", "minus", "minus", "nie", "i", "lub",
    ]),
    ("pt", [
        "maior que", "menor que", "maior ou igual a", "menor ou igual a",
        "diferente de", "igual a", "mais", "menos", "menos", "não", "e", "ou",
    ]),
    ("ro", [
        "mai mare decât", "mai mic decât", "mai mare sau egal cu", "mai mic sau egal cu",
        "diferit de", "egal cu", "plus", "minus", "minus", "nu", "și", "sau",
    ]),
    ("ru", [
        "больше", "меньше", "больше или равно", "меньше или равно",
        "не равно", "равно", "плюс", "минус", "минус", "не", "и", "или",
    ]),
    ("sk", [
        "väčšie ako", "menšie ako", "väčšie alebo rovné", "menšie alebo rovné",
        "nerovná sa", "rovná sa", "plus", "mínus", "mínus", "nie", "a", "alebo",
    ]),
    ("sl", [
        "večje od", "manjše od", "večje ali enako", "manjše ali enako",
        "ni enako", "je enako", "plus", "minus", "minus", "ne", "in", "ali",
    ]),
    ("sv", [
        "större än", "mindre än", "större än eller lika med", "mindre än eller lika med",
        "skilt från", "lika med", "plus", "minus", "minus", "inte", "och", "eller",
    ]),
    ("tr", [
        "büyüktür", "küçüktür", "büyük eşittir", "küçük eşittir",
        "eşit değildir", "eşittir", "artı", "eksi", "eksi", "değil", "ve", "veya",
    ]),
    ("uk", [
        "більше", "менше", "більше або дорівнює", "менше або дорівнює",
        "не дорівнює", "дорівнює", "плюс", "мінус", "мінус", "не", "і", "або",
    ]),
    ("vi", [
        "lớn hơn", "nhỏ hơn", "lớn hơn hoặc bằng", "nhỏ hơn hoặc bằng",
        "khác", "bằng", "cộng", "trừ", "âm", "không", "và", "hoặc",
    ]),
];

#[cfg(test)]
mod tests {
    use super::super::{KNOWN, Reader};
    use super::*;

    /// What `markdown` is read as in `lang`, in one line.
    fn said(markdown: &str, lang: &str) -> String {
        let marked = super::super::marked(markdown);
        super::super::unmarked(&worded(&marked, lang))
    }

    /// Signs in code are said, those that compare above all.
    #[test]
    fn signs_in_code_are_said() {
        for (code, words) in [
            ("len >= 128", "len greater than or equal to 128"),
            ("len>=128", "len greater than or equal to 128"),
            ("len <= max_size", "len less than or equal to max size"),
            ("a > b", "a greater than b"),
            ("i<n", "i less than n"),
            ("x>0", "x greater than 0"),
            ("x<-1", "x less than minus 1"),
            ("> 128", "greater than 128"),
            ("<10ms", "less than 10ms"),
            (">", "greater than"),
            ("n != 0", "n not equal to 0"),
            ("a === b", "a equals b"),
            ("!is_empty()", "not is empty"),
            ("a && !b", "a and not b"),
            ("x > 0 || y < 5", "x greater than 0 or y less than 5"),
            ("i<n && j>m", "i less than n and j greater than m"),
            ("-1", "minus 1"),
            ("return -1", "return minus 1"),
            ("len - 1", "len minus 1"),
            ("n-1", "n minus 1"),
            ("x = -y", "x equals minus y"),
            ("lr=1e-5", "lr equals 1e minus 5"),
            ("x += 1", "x plus equals 1"),
            ("if len(items) > 0", "if len items greater than 0"),
            ("user.age > 18", "user dot age greater than 18"),
            ("python >= 3.10", "python greater than or equal to 3.10"),
            ("WHERE age > limit", "WHERE age greater than limit"),
        ] {
            assert_eq!(said(&format!("`{code}`"), "en"), words, "{code}");
        }
    }

    /// What is written with the same characters and is no sign is not said.
    #[test]
    fn what_only_looks_like_a_sign_is_not_said() {
        for (code, words) in [
            ("Vec<u8>", "Vec u8"),
            ("HashMap<String, Vec<u8>>", "Hash Map String Vec u8"),
            ("Result<T, Box<dyn Error>>", "Result T Box dyn Error"),
            ("Array<3>", "Array 3"),
            ("<div>", "div"),
            ("</div>", "div"),
            ("fn(a) -> Result<T>", "fn a Result T"),
            ("x => x.id", "x x dot id"),
            ("a << 2", "a 2"),
            ("ls -l", "ls l"),
            ("head -5", "head 5"),
            ("git log --oneline", "git log oneline"),
            ("cat notes > copy", "cat notes copy"),
            ("utf-8", "utf 8"),
            ("gpt-4", "gpt 4"),
            ("apt-get", "apt get"),
            ("<day>-<hour>", "day hour"),
            ("println!(x)", "println x"),
            ("C++", "C++"),
            ("i++", "i++"),
        ] {
            assert_eq!(said(&format!("`{code}`"), "en"), words, "{code}");
        }
        for text in [
            "Open File > Settings > General.",
            "It is fast - and small.",
            "See pages 3-5.",
            "From 80%-90% of them.",
            "It is a well-known one.",
            "C++ and C# work.",
            "Since<sup>1.9.0</sup> it does.",
            "在 3月-5月 之间。",
        ] {
            assert_eq!(said(text, "en"), text);
        }
    }

    /// In a sentence too, where it can be nothing else.
    #[test]
    fn signs_in_a_sentence_are_said() {
        for (text, words) in [
            ("It returns -1.", "It returns minus 1."),
            (
                "When x >= 3, stop.",
                "When x greater than or equal to 3, stop.",
            ),
            ("Usage is > 80%.", "Usage is greater than 80%."),
            ("It needs x ≠ 0.", "It needs x not equal to 0."),
            ("If `a` > `b`, stop.", "If a greater than b, stop."),
            ("React + Rust", "React plus Rust"),
            ("The rate is 1e-4.", "The rate is 1e minus 4."),
            ("Here x = 5.", "Here x equals 5."),
        ] {
            assert_eq!(said(text, "en"), words, "{text}");
        }
        assert_eq!(
            said("长度>10 时返回 -1。", "zh"),
            "长度 大于 10 时返回 负 1。"
        );
    }

    /// Where a language says it after both, the words come after what the
    /// sign is before, as far as the next.
    #[test]
    fn a_language_that_says_it_last_has_it_last() {
        for (code, words) in [
            ("`len >= 128`일 때", "len 값이 128 이상 일 때"),
            (
                "`a > n - 1 && b < 2`",
                "a 값이 n 빼기 1 초과 그리고 b 값이 2 미만",
            ),
            ("`> 128`", "128 초과"),
            ("`>`", "초과"),
            ("CPU > 80%이면", "CPU 값이 80% 초과 이면"),
            ("x >= `max_len`.", "x 값이 max len 이상."),
        ] {
            assert_eq!(said(code, "ko"), words, "{code}");
        }
        assert_eq!(said("`n < 3`", "hi"), "n 3 से छोटा");
    }

    /// Every language a voice speaks has words for each, and only words.
    #[test]
    fn every_language_has_its_words() {
        let codes: Vec<&str> = WORDS.iter().map(|(code, _)| *code).collect();
        for lang in KNOWN {
            assert_eq!(codes.iter().filter(|c| *c == lang).count(), 1, "{lang}");
        }
        assert_eq!(codes.len(), KNOWN.len());
        for (lang, row) in &WORDS {
            for words in row {
                let bare = words.replace("{b}", "");
                assert!(!bare.trim().is_empty(), "{lang}");
                let said = |c: char| c.is_alphabetic() || " ,-".contains(c) || is_mark(c);
                assert!(bare.chars().all(said), "{lang}: {words}");
            }
        }
    }

    /// A vowel's mark of Devanagari, which is no letter by itself.
    fn is_mark(c: char) -> bool {
        ('\u{0900}'..='\u{097F}').contains(&c)
    }

    /// A reader says them in the language of each sentence, which a sign
    /// does not tell; and none is ever left as the character that holds it.
    #[test]
    fn a_reader_says_signs_in_its_sentences_language() {
        let mut reader = Reader::new(None, |_, _| String::new());
        let read = reader.next(
            "当 `len >= 128` 时会走慢路径。\n\nDie Funktion ist nicht für `n < 0` und wird dann -1.",
            true,
        );
        let read: Vec<(&str, &str)> = read.iter().map(|s| (s.lang, s.text.as_str())).collect();
        assert_eq!(
            read,
            [
                ("zh", "当 len 大于等于 128 时会走慢路径。"),
                (
                    "de",
                    "Die Funktion ist nicht für n kleiner als 0 und wird dann minus 1."
                ),
            ]
        );
    }

    /// Scraps of signs are got through.
    #[test]
    fn scraps_of_signs_are_got_through() {
        for text in [
            "<", ">", "-", "!", "&&", "||", "=", "+", "<=", "-->", "<->", "`<`>", "`-", "`!!x`",
            "`a<`", "`<>`", "`>>`", "x>", "-.", "`-.5`", "`--`", "`e-5`", "≥", "`≥`", "`x ≥`",
        ] {
            for (lang, _) in &WORDS {
                let said = said(text, lang);
                assert!(!said.chars().any(|c| Sign::of(c).is_some()), "{text}");
            }
        }
    }
}
