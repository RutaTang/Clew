//! Words the Chinese voice has no sounds for, given sounds.
//!
//! sherpa-onnx's Kokoro says a word of English by looking it up in the
//! model's own list (`lexicon-us-en.txt`) and passes over, without a word,
//! any that is not there: of an answer about code, `API`, `JSON`, `struct`
//! and `GitHub`, and the plain plurals and past forms the list leaves to
//! whoever reads it (results, returned). So each sentence is gone through
//! first ([`Words::sayable`]), and every such word written as the sounds it
//! is made of: as said in code (`code-words.txt`), letter by letter, as a
//! form of a word the list has, as words of it run together, and failing
//! all those as its spelling reads ([`crate::spelling`]).
//!
//! A sound is written as a word of its own, which a short list of Clew's
//! gives its symbol ([`sounds_list`]), and a word's sounds are joined by
//! hyphens: sherpa-onnx looks up what is between hyphens part by part, and
//! says the parts as one word. Letters said one by one are words of their
//! own: run into one word, a fifth more of them were not made out.
//!
//! The marks around a word are put aside on the way: `（main）` was looked
//! up brackets and all, and not found. Chinese is left as it is written.

use std::collections::HashMap;
use std::path::Path;

/// The symbols of English the model is trained on, each a sound or its
/// stress: those of its list. A symbol's place here names its word.
const SOUNDS: &str = "AIOQWYbdfhijklmnpstuvwzæðŋɑɔəɛɜɡɪɹɾʃʊʌʒʔʤʧˈˌθᵊᵻ";

/// How words of code are said (`code-words.txt`).
const CODE_WORDS: &str = include_str!("code-words.txt");

/// The word `symbol` is written as: no word of any language.
fn sound_word(symbol: char) -> Option<String> {
    let place = SOUNDS.chars().position(|s| s == symbol)? as u8;
    let letter = |n: u8| char::from(b'a' + n);
    Some(format!("zq{}{}", letter(place / 26), letter(place % 26)))
}

/// The list sherpa-onnx is given beside the model's own: each sound's word
/// ([`sound_word`]), and the sound.
pub fn sounds_list() -> String {
    SOUNDS
        .chars()
        .filter_map(|s| Some(format!("{} {s}\n", sound_word(s)?)))
        .collect()
}

/// `sounds`, words with spaces between, as the sentence holds them: each
/// sound its word, those of one word joined.
fn written(sounds: &str) -> String {
    let words: Vec<String> = sounds
        .split_whitespace()
        .map(|word| {
            let sounds: Vec<String> = word.chars().filter_map(sound_word).collect();
            sounds.join("-")
        })
        .collect();
    words.join(" ")
}

/// How a word of `code-words.txt` is said.
#[derive(Debug, Clone, Copy)]
enum Own {
    /// Letter by letter.
    Letters,
    /// As these words, or letters.
    Words(&'static str),
    /// With these sounds.
    Sounds(&'static str),
}

/// The words the voice can say: the model's list, and Clew's own.
pub struct Words {
    /// `lexicon-us-en.txt`, whole.
    list: String,
    /// Where each of its lines begins, in the order of their words.
    lines: Vec<u32>,
    own: HashMap<&'static str, Own>,
}

impl Words {
    /// The list of the model in `dir`, where it can be read.
    pub fn read(dir: &Path) -> Option<Words> {
        std::fs::read_to_string(dir.join("lexicon-us-en.txt"))
            .map(Words::new)
            .ok()
    }

    fn new(list: String) -> Words {
        let mut lines = Vec::new();
        let mut at = 0;
        for line in list.split_inclusive('\n') {
            if !line.trim().is_empty() {
                lines.push(at as u32);
            }
            at += line.len();
        }
        lines.sort_by_key(|&at| entry(&list, at).0);
        Words {
            list,
            lines,
            own: own_words(),
        }
    }

    /// The sounds the model's list gives `word`, in lower case.
    fn listed(&self, word: &str) -> Option<String> {
        let at = self
            .lines
            .binary_search_by_key(&word, |&at| entry(&self.list, at).0)
            .ok()?;
        let (_, sounds) = entry(&self.list, self.lines[at]);
        Some(sounds.split_whitespace().collect())
    }

    /// `word`'s sounds, in lower case: Clew's own, or the model's.
    fn known(&self, word: &str) -> Option<String> {
        match self.own.get(word) {
            Some(Own::Sounds(sounds)) => Some((*sounds).to_string()),
            Some(Own::Letters) => Some(self.letters(word)),
            Some(Own::Words(words)) => {
                let said: Option<Vec<String>> = words.split(' ').map(|w| self.known(w)).collect();
                Some(said?.join(" "))
            }
            None => self.listed(word),
        }
    }

    /// `word` said letter by letter, each a word.
    fn letters(&self, word: &str) -> String {
        let said: Vec<String> = word
            .chars()
            .filter_map(|c| self.listed(c.encode_utf8(&mut [0; 4])))
            .collect();
        said.join(" ")
    }

    /// `text` with every word in it one the voice can say.
    pub fn sayable(&self, text: &str) -> String {
        let chars: Vec<char> = text.chars().map(plain).collect();
        let mut out = String::new();
        let mut i = 0;
        while i < chars.len() {
            let rest = &chars[i..];
            let before = i.checked_sub(1).map(|b| chars[b]);
            let (said, used) = if rest[0].is_ascii_digit() {
                number(rest)
            } else if rest[0].is_ascii_alphabetic() {
                self.word(rest)
            } else if let Some(name) = greek(rest[0]) {
                (self.part(name), 1)
            } else {
                mark(rest, before)
            };
            if said == " " && out.ends_with(' ') {
                // One space where several marks were.
            } else {
                out.push_str(&said);
            }
            i += used;
        }
        out
    }

    /// The word `text` begins with, hyphens and apostrophes within it, as
    /// the voice can say it; and how many characters it took.
    fn word(&self, text: &[char]) -> (String, usize) {
        let letter = |i: usize| text.get(i).is_some_and(char::is_ascii_alphabetic);
        let mut end = 0;
        while letter(end) || (matches!(text.get(end), Some('-' | '\'')) && letter(end + 1)) {
            end += 1;
        }
        let word: String = text[..end].iter().collect();
        let lower = word.to_ascii_lowercase();
        // A language named with a mark after its letter: C++, C#, F#.
        if end == 1 && text[1..].starts_with(&['+', '+']) {
            return (format!("{word}加加"), 3);
        }
        if end == 1 && text.get(1) == Some(&'#') {
            return (format!("{word} {}", self.part("sharp")), 2);
        }
        let said = if word.contains('-') && self.listed(&lower).is_some() {
            word
        } else {
            let parts: Vec<String> = word.split('-').map(|part| self.part(part)).collect();
            parts.join(" ")
        };
        // `n-1` is a sum; the hyphen of UTF-8 only joins.
        let hyphen =
            text.get(end) == Some(&'-') && text.get(end + 1).is_some_and(char::is_ascii_digit);
        if hyphen && end == 1 && text[0].is_ascii_lowercase() {
            return (said + "减", 2);
        }
        (said, end + usize::from(hyphen))
    }

    /// A word without hyphens as the voice can say it: as it is where the
    /// model's list has it, else as sounds; the words of a name written
    /// together (HTTPServer) one by one.
    fn part(&self, word: &str) -> String {
        let lower = word.to_ascii_lowercase();
        if !self.own.contains_key(lower.as_str()) && self.listed(&lower).is_some() {
            // In capitals, a country and a department, not two small words.
            return match word {
                "US" | "IT" => written(&self.letters(&lower)),
                _ => word.to_string(),
            };
        }
        if let Some(sounds) = self.known(&lower) {
            return written(&sounds);
        }
        // An abbreviation's plural: APIs, LLMs.
        if let Some(one) = word.strip_suffix('s')
            && one.len() > 1
            && one.bytes().all(|b| b.is_ascii_uppercase())
        {
            return written(&plural(self.letters_or_known(&one.to_ascii_lowercase())));
        }
        // Short and in capitals, it is an abbreviation, whatever words its
        // letters hold (WCAG).
        let short = lower.len() <= 5 && word.bytes().all(|b| b.is_ascii_uppercase());
        if lower.len() > 2
            && lower.contains(VOWELS)
            && let Some(sounds) = if short {
                self.form(&lower, &|stem| self.known(stem))
            } else {
                self.of_known(&lower)
            }
        {
            return written(&sounds);
        }
        let pieces = pieces(word);
        if pieces.len() > 1 {
            let said: Vec<String> = pieces.iter().map(|piece| self.part(piece)).collect();
            return said.join(" ");
        }
        written(&self.unknown(word))
    }

    /// The sounds of a word nothing known leads to.
    fn unknown(&self, word: &str) -> String {
        let lower: String = word
            .chars()
            .filter(char::is_ascii_alphabetic)
            .map(|c| c.to_ascii_lowercase())
            .collect();
        let capitals = word.chars().all(|c| c.is_ascii_uppercase());
        if lower.len() <= 2 || !lower.contains(VOWELS) || (capitals && lower.len() <= 5) {
            return self.letters(&lower);
        }
        // Consonants no word of English begins with are letters before it:
        // the `c` of `csproj`, all of `rgba`.
        let apart = (0..lower.len())
            .find(|&at| begins_a_word(&lower[at..]))
            .unwrap_or(lower.len());
        match apart {
            0 => crate::spelling::sounds(&lower),
            _ if lower.len() <= 4 => self.letters(&lower),
            _ => {
                let (first, rest) = lower.split_at(apart);
                self.letters(first) + " " + &crate::spelling::sounds(rest)
            }
        }
    }

    /// An abbreviation, in lower case, by its letters or as it is known.
    fn letters_or_known(&self, word: &str) -> String {
        self.known(word).unwrap_or_else(|| self.letters(word))
    }

    /// The sounds of a form of a known word, or of known words run
    /// together.
    fn of_known(&self, word: &str) -> Option<String> {
        let form = |stem: &str| self.form(stem, &|stem| self.known(stem));
        // A form of a form (embeddings, canonicalized) has one of these
        // last; any other ending there is the word's own (thiserror).
        let twice = word.ends_with("s") || word.ends_with("ed") || word.ends_with("ing");
        form(word)
            .or_else(|| twice.then(|| self.form(word, &form)).flatten())
            .or_else(|| self.compound(word))
            .or_else(|| {
                let of = |stem: &str| self.compound(stem);
                twice.then(|| self.form(word, &of)).flatten()
            })
    }

    /// `word` as a known word with an ending: a plural, a past, a maker of
    /// something. `of` gives the sounds of what the ending is taken from.
    fn form(&self, word: &str, of: &dyn Fn(&str) -> Option<String>) -> Option<String> {
        // A stem of a letter or two is nearly always chance (`des`), but
        // for one Clew knows (ids).
        let of = |stem: &str| {
            (stem.len() > 2 || self.own.contains_key(stem))
                .then(|| of(stem))
                .flatten()
        };
        let doubled = |stem: &str| -> Option<String> {
            let b = stem.as_bytes();
            let twice = b.len() > 3 && b[b.len() - 1] == b[b.len() - 2];
            twice.then(|| of(&stem[..stem.len() - 1])).flatten()
        };
        // What an ending that begins with a vowel is put to: stop(p)ing,
        // pars(e)ing, return-ing.
        let stem = |ending: &str| -> Option<String> {
            let stem = word.strip_suffix(ending)?;
            (!stem.ends_with('e'))
                .then(|| of(&format!("{stem}e")))
                .flatten()
                .or_else(|| of(stem))
                .or_else(|| doubled(stem))
        };
        let with = |stem: Option<String>, ending: &str| Some(stem? + ending);
        if let Some(stem) = word.strip_suffix("'s") {
            return of(stem).map(plural);
        }
        if !word.ends_with("ss")
            && let Some(one) = word.strip_suffix('s')
            && let Some(sounds) = of(one)
                .or_else(|| one.strip_suffix("ie").and_then(|s| of(&format!("{s}y"))))
                .or_else(|| one.strip_suffix('e').and_then(&of))
        {
            return Some(plural(sounds));
        }
        if let Some(short) = word.strip_suffix("ied")
            && let Some(sounds) = of(&format!("{short}y"))
        {
            return Some(past(sounds));
        }
        if let Some(sounds) = stem("ed") {
            return Some(past(sounds));
        }
        None.or_else(|| with(stem("ing").map(tapped), "ɪŋ"))
            .or_else(|| with(stem("er").map(tapped), "əɹ"))
            .or_else(|| with(stem("or").map(tapped), "əɹ"))
            .or_else(|| {
                let verb = format!("{}y", word.strip_suffix("ier")?);
                with(of(&verb), "əɹ")
            })
            .or_else(|| with(stem("able").map(tapped), "əbᵊl"))
            .or_else(|| with(stem("ize"), "ˌIz"))
            .or_else(|| with(word.strip_suffix("ly").and_then(&of), "li"))
            .or_else(|| with(word.strip_suffix("ness").and_then(&of), "nəs"))
            .or_else(|| with(word.strip_suffix("less").and_then(&of), "ləs"))
            .or_else(|| with(word.strip_suffix("ment").and_then(&of), "mənt"))
    }

    /// `word` as known words run together (webhook, testutil), a beginning
    /// put to one (rebuild, nonempty), or one with consonants that only
    /// letters can be beside it (println): the fewest and longest there
    /// are, the first of them the strongest.
    fn compound(&self, word: &str) -> Option<String> {
        if !word.bytes().all(|b| b.is_ascii_lowercase()) {
            return None;
        }
        let n = word.len();
        // The cheapest way to each place in the word: what it costs, and
        // the sounds up to there.
        let mut best: Vec<Option<(u32, String)>> = vec![None; n + 1];
        best[0] = Some((0, String::new()));
        for from in 0..n {
            let Some((cost, said)) = best[from].clone() else {
                continue;
            };
            for (to, best) in best.iter_mut().enumerate().skip(from + 1) {
                if (from, to) == (0, n) {
                    continue;
                }
                let Some((more, sounds)) = self.piece(word, from, to) else {
                    continue;
                };
                let cost = cost + more;
                if best.as_ref().is_none_or(|(c, _)| cost < *c) {
                    // Of what is run together, the first is the strongest;
                    // letters, with spaces around them, are apart from it.
                    let strong = said.rsplit(' ').next().is_some_and(|w| w.contains('ˈ'));
                    let sounds = if strong && !sounds.contains(' ') {
                        sounds.replace('ˈ', "ˌ")
                    } else {
                        sounds
                    };
                    *best = Some((cost, format!("{said}{sounds}")));
                }
            }
        }
        let (cost, said) = best.pop()??;
        (cost <= DEAREST).then(|| said.trim().to_string())
    }

    /// The piece of `word` between two places in it, and what it costs a
    /// [`compound`](Self::compound): a word of three letters, which may be
    /// there by chance, more than a longer one, and letters said one by one
    /// the most. What is said as several words has spaces around it.
    fn piece(&self, word: &str, from: usize, to: usize) -> Option<(u32, String)> {
        let piece = &word[from..to];
        let n = piece.len() as u32;
        if from == 0
            && let Some((_, sounds, cost)) = BEGINNINGS.iter().find(|(b, _, _)| *b == piece)
        {
            return Some((*cost, (*sounds).to_string()));
        }
        if n >= 3
            && let Some(sounds) = self
                .known(piece)
                .or_else(|| (n > 4).then(|| self.form(piece, &|stem| self.listed(stem)))?)
        {
            let sounds = if sounds.contains(' ') {
                format!(" {sounds} ")
            } else {
                sounds
            };
            return Some((if n == 3 { 14 } else { 10 }, sounds));
        }
        if n > 4 || piece.contains(VOWELS) {
            return None;
        }
        // The `f` of flate, the `b` of Colab and the `sp` of resp are read
        // with the rest; the `c` of cmake and the `l` of jsonl are not.
        let before = &word[..from];
        let read = if from == 0 {
            begins_a_word(word)
        } else {
            (n == 1 && before.ends_with(['a', 'i', 'o', 'u']))
                || BEGINNINGS.iter().any(|(b, _, _)| *b == before)
        };
        let cost = match n {
            1 if (1..4).contains(&from) => 26,
            1 => 22,
            _ if from == 0 => 20 + n,
            _ => 21 + n,
        };
        (!read).then(|| (cost, format!(" {} ", self.letters(piece))))
    }
}

/// The letters a word needs one of to be read as a word.
const VOWELS: [char; 6] = ['a', 'e', 'i', 'o', 'u', 'y'];

/// The most a [`Words::compound`] may cost: three words, or a longer one and
/// a few consonants. Past that it is chance, and the spelling reads better.
const DEAREST: u32 = 36;

/// What is put before a word to make another, its sounds, and what it costs
/// a [`Words::compound`]: a small word, which begins many others, the most.
const BEGINNINGS: &[(&str, &str, u32)] = &[
    ("non", "nˌɑn", 12),
    ("pre", "pɹi", 12),
    ("sub", "sˌʌb", 12),
    ("multi", "mˌʌlti", 12),
    ("inter", "ˌɪntəɹ", 12),
    ("re", "ɹi", 14),
    ("de", "di", 14),
    ("un", "ˌʌn", 14),
    ("no", "nˌO", 14),
    ("py", "pˈI", 14),
    ("as", "æz", 24),
    ("go", "ɡˌO", 24),
    ("is", "ɪz", 24),
    ("my", "mI", 24),
    ("on", "ˌɑn", 24),
    ("to", "tə", 24),
];

/// The consonants a word of English may begin with.
const ONSETS: &str = " b bl br c ch chr cl cr d dr dw f fl fr g gh gl gn gr h j k kh kl kn kr l m \
                      n p ph pl pr ps qu r rh s sc sch scr sh shr sk sl sm sn sp sph spl spr sq \
                      st str sw t th thr tr ts tw v w wh wr x z zh ";

/// Whether `word` begins as a word of English may: with a vowel, or
/// consonants that stand together before one.
fn begins_a_word(word: &str) -> bool {
    let first = word.find(VOWELS).unwrap_or(word.len());
    // `y` before a vowel is a consonant itself (yacc).
    first == 0 || (first < word.len() && ONSETS.contains(&format!(" {} ", &word[..first])))
}

/// The word and the sounds on the line of `list` that begins at `at`.
fn entry(list: &str, at: u32) -> (&str, &str) {
    let line = list[at as usize..].lines().next().unwrap_or_default();
    line.split_once(' ').unwrap_or((line, ""))
}

/// The words of `code-words.txt`.
fn own_words() -> HashMap<&'static str, Own> {
    let mut own = HashMap::new();
    for line in CODE_WORDS.lines() {
        if let Some(letters) = line.strip_prefix('*') {
            own.extend(letters.split_whitespace().map(|w| (w, Own::Letters)));
        } else if line.starts_with('#') {
            // A remark.
        } else if let Some((word, words)) = line.split_once(": ") {
            own.insert(word, Own::Words(words));
        } else if let Some((word, sounds)) = line.split_once(' ') {
            own.insert(word, Own::Sounds(sounds));
        }
    }
    own
}

/// `sounds` with the ending of a plural, of "it does", or of "of it".
fn plural(sounds: String) -> String {
    let ending = match sounds.chars().last() {
        Some('p' | 't' | 'k' | 'f' | 'θ') => "s",
        Some('s' | 'z' | 'ʃ' | 'ʒ' | 'ʧ' | 'ʤ') => "ᵻz",
        _ => "z",
    };
    sounds + ending
}

/// `sounds` with the ending of a past.
fn past(sounds: String) -> String {
    match sounds.chars().last() {
        Some('p' | 'k' | 'f' | 'θ' | 'ʃ' | 's' | 'ʧ') => sounds + "t",
        Some('t' | 'd') => tapped(sounds) + "ᵻd",
        _ => sounds + "d",
    }
}

/// `sounds` as they are before a vowel: a `t` between two is tapped.
fn tapped(sounds: String) -> String {
    match sounds.strip_suffix('t') {
        Some(before) if before.ends_with(|c| "AIOWYiuæɑəɛɪɹʊʌ".contains(c)) => {
            format!("{before}ɾ")
        }
        _ => sounds,
    }
}

/// The words of a name written together, by their capitals: HTTPServer is
/// HTTP and Server; URLs, an abbreviation and its plural, is one.
fn pieces(word: &str) -> Vec<&str> {
    let b = word.as_bytes();
    let mut cuts = vec![0];
    for i in 1..b.len() {
        let after = b.get(i + 1);
        let begins = b[i].is_ascii_uppercase()
            && (b[i - 1].is_ascii_lowercase() || after.is_some_and(u8::is_ascii_lowercase));
        let plural = after == Some(&b's') && i + 2 == b.len() && b[i - 1].is_ascii_uppercase();
        if begins && !plural {
            cuts.push(i);
        }
    }
    cuts.push(b.len());
    cuts.windows(2).map(|w| &word[w[0]..w[1]]).collect()
}

/// The number `text` begins with, as the model's rules read it whole: its
/// thousands' commas gone, a version's dots said, a percentage the Chinese
/// way round, and several with one mark between them ([`numbers`]) as what
/// they are together.
fn number(text: &[char]) -> (String, usize) {
    let digits = |from: usize| {
        text[from.min(text.len())..]
            .iter()
            .take_while(|c| c.is_ascii_digit())
            .count()
    };
    let between = text.get(digits(0)).copied();
    if let Some(between @ ('-' | '/' | ':')) = between {
        let mut groups = vec![text[..digits(0)].iter().collect::<String>()];
        let mut end = digits(0);
        while text.get(end) == Some(&between) && digits(end + 1) > 0 {
            let more = digits(end + 1);
            groups.push(text[end + 1..=end + more].iter().collect());
            end += 1 + more;
        }
        // The last of them may be more than these digits (1-2.5, 10-20%).
        let goes_on = text.get(end) == Some(&'.') && digits(end + 1) > 0;
        if groups.len() > 1
            && !goes_on
            && text.get(end) != Some(&'%')
            && let Some(said) = numbers(&groups, between)
        {
            return (said, end);
        }
    }
    let mut end = digits(0);
    let mut said: String = text[..end].iter().collect();
    if end <= 3 {
        while text.get(end) == Some(&',') && digits(end + 1) == 3 {
            said.extend(&text[end + 1..end + 4]);
            end += 4;
        }
    }
    let mut dots = 0;
    while text.get(end) == Some(&'.') && digits(end + 1) > 0 {
        let more = digits(end + 1);
        said.extend(&text[end..=end + more]);
        end += 1 + more;
        dots += 1;
    }
    if dots > 1 {
        said = said.replace('.', "点");
    }
    if text.get(end) == Some(&'%') {
        return (format!("百分之{said}"), end + 1);
    }
    (said, end)
}

/// `groups` of digits with the mark `between` them, as what they are: a
/// date (2026-12-31, 2026/12/31), a time (10:30), a fraction (1/2), a range
/// (3-5), or, of more with hyphens, a telephone's, digit by digit. None when
/// they are nothing of these.
fn numbers(groups: &[String], between: char) -> Option<String> {
    let plain = |group: &str| match group.trim_start_matches('0') {
        "" => "0".to_string(),
        rest => rest.to_string(),
    };
    let lens: Vec<usize> = groups.iter().map(String::len).collect();
    Some(match (between, groups, &lens[..]) {
        ('-' | '/', [year, month, day], [4, 1..=2, 1..=2]) => {
            format!("{}年{}月{}日", plain(year), plain(month), plain(day))
        }
        (':', [hour, minute], [2, 2]) => match minute.as_str() {
            "00" => format!("{}点", plain(hour)),
            _ => format!("{}点{}分", plain(hour), plain(minute)),
        },
        ('/', [part, whole], [1..=3, 1..=3]) => {
            format!("{}分之{}", plain(whole), plain(part))
        }
        ('-', [from, to], [1..=4, 1..=4]) => format!("{}到{}", plain(from), plain(to)),
        ('-', _, _) => {
            let digit = |c: char| {
                "零一二三四五六七八九"
                    .chars()
                    .nth(c as usize - '0' as usize)
            };
            let said: Vec<String> = groups
                .iter()
                .map(|group| group.chars().filter_map(digit).collect())
                .collect();
            said.join(" ")
        }
        _ => return None,
    })
}

/// The mark `text` begins with, after `before`: a sign as its word, one
/// that touches a word of English as a space, and any other as it is.
fn mark(text: &[char], before: Option<char>) -> (String, usize) {
    let c = text[0];
    let next = text.get(1).copied();
    let number_next = next.is_some_and(|n| n.is_ascii_digit());
    // What is beside a bracket of code (Array<string>) or a reference
    // (&str), where a sum has a space, a number or Chinese.
    let code = |c: Option<char>| c.is_some_and(|c| c.is_ascii() && !c.is_ascii_whitespace());
    let bracket = match c {
        '<' => code(next) && !number_next && next != Some('='),
        '>' => code(before) && !number_next && next != Some('='),
        '&' => {
            code(next) && next != Some('&') && !before.is_some_and(|b| b.is_ascii_alphanumeric())
        }
        _ => false,
    };
    if bracket {
        return (" ".into(), 1);
    }
    let signs: &[(&str, &str)] = &[
        ("->", " "),
        ("=>", " "),
        ("===", "等于"),
        ("!==", "不等于"),
        ("==", "等于"),
        ("!=", "不等于"),
        ("<=", "小于等于"),
        (">=", "大于等于"),
        ("&&", "和"),
        ("=", "等于"),
        ("<", "小于"),
        (">", "大于"),
        ("&", "和"),
        ("+", "加"),
        ("×", "乘"),
        ("÷", "除以"),
        ("≤", "小于等于"),
        ("≥", "大于等于"),
        ("≠", "不等于"),
        ("≈", "约等于"),
        ("±", "正负"),
        ("℃", "摄氏度"),
        ("@", " at "),
    ];
    for (sign, said) in signs {
        let used = sign.chars().count();
        if text.len() >= used && sign.chars().eq(text[..used].iter().copied()) {
            return ((*said).to_string(), used);
        }
    }
    let after_number = before.is_some_and(|b| b.is_ascii_digit() || b == '%');
    let kept = match c {
        '-' | '~' if number_next && after_number => return ("到".into(), 1),
        '-' if number_next && before.is_none_or(|b| b != '-' && !b.is_ascii_alphabetic()) => {
            return ("负".into(), 1);
        }
        '/' if number_next && after_number => true,
        _ if c.is_alphanumeric() || ",.!?;:，。！？；：、… \n\t".contains(c) => true,
        _ => {
            let word = |c: Option<&char>| c.is_some_and(char::is_ascii_alphanumeric);
            !word(before.as_ref()) && !word(next.as_ref())
        }
    };
    (if kept { c } else { ' ' }.to_string(), 1)
}

/// `c`, a letter with an accent as the letter, and the apostrophe, a short
/// dash and the full width of a letter, digit or sign as their plain ones.
fn plain(c: char) -> char {
    match c {
        '’' => '\'',
        '–' | '−' => '-',
        'Ａ'..='Ｚ'
        | 'ａ'..='ｚ'
        | '０'..='９'
        | '％'
        | '＋'
        | '－'
        | '＝'
        | '＜'
        | '＞'
        | '＆'
        | '＠'
        | '＃'
        | '～' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
        'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
        'À'..='Å' => 'A',
        'ç' | 'ć' | 'č' => 'c',
        'è'..='ë' | 'ē' | 'ę' | 'ě' => 'e',
        'È'..='Ë' => 'E',
        'ì'..='ï' | 'ī' => 'i',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò'..='ö' | 'ø' | 'ō' | 'ő' => 'o',
        'Ò'..='Ö' | 'Ø' => 'O',
        'ł' => 'l',
        'ř' => 'r',
        'ś' | 'š' | 'ş' => 's',
        'Š' => 'S',
        'ù'..='ü' | 'ū' | 'ů' | 'ű' => 'u',
        'Ù'..='Ü' => 'U',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        'Ž' => 'Z',
        c => c,
    }
}

/// The name of a letter of Greek.
fn greek(c: char) -> Option<&'static str> {
    Some(match c {
        'α' => "alpha",
        'β' => "beta",
        'γ' | 'Γ' => "gamma",
        'δ' | 'Δ' => "delta",
        'ε' | 'ϵ' => "epsilon",
        'ζ' => "zeta",
        'η' => "eta",
        'θ' | 'Θ' => "theta",
        'λ' | 'Λ' => "lambda",
        'μ' | 'µ' => "mu",
        'ν' => "nu",
        'ξ' => "xi",
        'π' | 'Π' => "pi",
        'ρ' => "rho",
        'σ' | 'Σ' => "sigma",
        'τ' => "tau",
        'φ' | 'ϕ' | 'Φ' => "phi",
        'χ' => "chi",
        'ψ' | 'Ψ' => "psi",
        'ω' | 'Ω' => "omega",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The voice's list, for these tests: its letters, and a few words.
    const LIST: &str = "\
a A
able ˈA b ᵊ l
agent ˈA ʤ ᵊ n t
b b ˈ i
by b I
c s ˈ i
class k l ˈ æ s
code k ˈ O d
d d ˈ i
e ˈ i
error ˈ ɛ ɹ ə ɹ
f ˈ ɛ f
g ʤ ˈ i
get ɡ ɛ t
h ˈ A ʧ
hook h ˈ ʊ k
host h ˈ O s t
i ˈ I
id ˈ ɪ d
it ɪ t
j ʤ ˈ A
k k ˈ A
l ˈ ɛ l
late l ˈ A t
library l ˈ I b ɹ ˌ ɛ ɹ i
local l ˈ O k ᵊ l
m ˈ ɛ m
main m ˈ A n
make m ˈ A k
my m I
n ˈ ɛ n
o ˈ O
open-source ˈ O p ᵊ n s ˌ ɔ ɹ s
p p ˈ i
parse p ˈ ɑ ɹ s
print p ɹ ˈ ɪ n t
q k j ˈ u
r ˈ ɑ ɹ
result ɹ ə z ˈ ʌ l t
s ˈ ɛ s
server s ˈ ɜ ɹ v ə ɹ
sharp ʃ ˈ ɑ ɹ p
stop s t ˈ ɑ p
t t ˈ i
this ð ɪ s
u j ˈ u
user j ˈ u z ə ɹ
v v ˈ i
w d ˈ ʌ b ᵊ l j u
wait w ˈ A t
web w ˈ ɛ b
x ˈ ɛ k s
y w ˈ I
z z ˈ i
";

    fn words() -> Words {
        Words::new(LIST.to_string())
    }

    /// `text` as the voice is given it, each word of sounds as the sounds.
    fn given(text: &str) -> String {
        let symbol = |word: &str| {
            SOUNDS
                .chars()
                .find(|s| sound_word(*s).as_deref() == Some(word))
        };
        let mut out = String::new();
        let said = words().sayable(text);
        let mut rest = said.as_str();
        while let Some(c) = rest.chars().next() {
            let end = rest
                .find(|c: char| !c.is_ascii_alphabetic())
                .unwrap_or(rest.len());
            if end == 0 {
                out.push(c);
                rest = &rest[c.len_utf8()..];
                continue;
            }
            match symbol(&rest[..end]) {
                Some(sound) => {
                    out.push(sound);
                    // The hyphen that joins it to the next.
                    rest = rest[end..].strip_prefix('-').unwrap_or(&rest[end..]);
                }
                None => {
                    out.push_str(&rest[..end]);
                    rest = &rest[end..];
                }
            }
        }
        out
    }

    /// What the voice reads by itself is left as it is written: Chinese,
    /// its marks too, and a word of English its list has.
    #[test]
    fn what_the_voice_knows_is_left_alone() {
        for text in [
            "如果文件不存在，它不会报错（见下文），而是用“默认值”。",
            "《说明》——第一章：开始……",
            "main 会调用 parse。",
            "它是 open-source 的。",
            "共 3000 个，约 3.5 万。",
        ] {
            assert_eq!(words().sayable(text), text);
        }
    }

    /// An abbreviation is said letter by letter, each letter a word; its
    /// plural has the ending; `it` in capitals is not the small word.
    #[test]
    fn abbreviations_are_said_by_letters() {
        assert_eq!(given("这个 API 返回"), "这个 A pˈi ˈI 返回");
        assert_eq!(given("HTML"), "ˈAʧ tˈi ˈɛm ˈɛl");
        assert_eq!(given("fn"), "ˈɛf ˈɛn");
        assert_eq!(given("WCAG"), "dˈʌbᵊlju sˈi A ʤˈi");
        assert_eq!(given("APIs 和 LLMs"), "A pˈi ˈIz 和 ˈɛl ˈɛl ˈɛmz");
        assert_eq!(given("id"), "ˈI dˈi");
        assert_eq!(given("IT 部门用 it"), "ˈI tˈi 部门用 it");
        // Beside Chinese with no space, it is found all the same.
        assert_eq!(given("调用API返回"), "调用A pˈi ˈI返回");
    }

    /// A plural, a past, or another form of a word the list has, which the
    /// list leaves out.
    #[test]
    fn forms_of_known_words_are_said() {
        for (word, sounds) in [
            ("results", "ɹəzˈʌlts"),
            ("errors", "ˈɛɹəɹz"),
            ("classes", "klˈæsᵻz"),
            ("libraries", "lˈIbɹˌɛɹiz"),
            ("waited", "wˈAɾᵻd"),
            ("stopped", "stˈɑpt"),
            ("parsing", "pˈɑɹsɪŋ"),
            ("parser", "pˈɑɹsəɹ"),
            ("parsers", "pˈɑɹsəɹz"),
            ("parseable", "pˈɑɹsəbᵊl"),
            ("user's", "jˈuzəɹz"),
            ("structs", "stɹˈʌkts"),
        ] {
            assert_eq!(given(word), sounds, "{word}");
        }
    }

    /// Words run together are said as they are made, the first the
    /// strongest; consonants no word begins with, beside one, as letters.
    #[test]
    fn words_run_together_are_said_as_their_words() {
        for (word, sounds) in [
            ("localhost", "lˈOkᵊlhˌOst"),
            ("webhooks", "wˈɛbhˌʊks"),
            ("reparse", "ɹipˈɑɹs"),
            ("println", "pɹˈɪnt ˈɛl ˈɛn"),
            ("cmake", "sˈi mˈAk"),
            ("thiserror", "ðɪsˈɛɹəɹ"),
            ("mysql", "mI ˈɛs kjˈu ˈɛl"),
            // Not an `f` and "late", nor "re" and letters.
            ("flate", "flˈAt"),
            ("resp", "ɹˈɛsp"),
        ] {
            assert_eq!(given(word), sounds, "{word}");
        }
    }

    /// A name written together is said as its words.
    #[test]
    fn names_are_said_as_their_words() {
        assert_eq!(given("HTTPServer"), "ˈAʧ tˈi tˈi pˈi sˈɜɹvəɹ");
        assert_eq!(given("getUserById"), "get User By ˈI dˈi");
        assert_eq!(given("parseURLs"), "pˈɑɹs jˈu ˈɑɹ ˈɛlz");
        assert_eq!(given("UTF-8"), "jˈu tˈi ˈɛf8");
        assert_eq!(given("C++ 和 C#"), "C加加 和 C sharp");
        assert_eq!(given("résult 用 α"), "result 用 ˈælfə");
    }

    /// A mark that touches a word hides it no more, and a sign is said.
    #[test]
    fn marks_beside_words_are_put_aside_and_signs_said() {
        assert_eq!(given("它（main）返回“error”。"), "它 main 返回 error 。");
        assert_eq!(given("（见 `main`）"), "（见 main ）");
        assert_eq!(given("a + b = c"), "a 加 b 等于 c");
        assert_eq!(given("a -> b"), "a b");
        assert_eq!(given("x >= 3"), "x 大于等于 3");
        assert_eq!(given("长度>10"), "长度大于10");
        assert_eq!(given("a < b，b > c"), "a 小于 b，b 大于 c");
        assert_eq!(given("a && b"), "a 和 b");
        // Of a type, they are not signs.
        assert_eq!(given("get<error> 和 &main"), "get error 和 main");
    }

    /// What a number was read without, or wrongly.
    #[test]
    fn numbers_are_said_whole() {
        for (text, said) in [
            ("下降了 50%", "下降了 百分之50"),
            ("1,234 个", "1234 个"),
            ("第 1,2 项", "第 1,2 项"),
            ("版本 1.2.3", "版本 1点2点3"),
            ("从 -5 度", "从 负5 度"),
            ("3-5 个", "3到5 个"),
            ("3–5 个", "3到5 个"),
            ("1.5~2 倍", "1.5到2 倍"),
            ("80%-90%", "百分之80到百分之90"),
            ("10-20%", "10到百分之20"),
            ("于 2026-12-31.", "于 2026年12月31日."),
            ("2026/1/5 起", "2026年1月5日 起"),
            ("在 10:30 开始", "在 10点30分 开始"),
            ("09:00 到 18:05", "9点 到 18点5分"),
            ("占 1/2。", "占 2分之1。"),
            ("比例 16:9", "比例 16:9"),
            ("拨打 138-0013-8000。", "拨打 一三八 零零一三 八零零零。"),
            ("2026-01-05 起", "2026年1月5日 起"),
            ("n-1 次", "n减1 次"),
            ("５０％", "百分之50"),
        ] {
            assert_eq!(given(text), said, "{text}");
        }
    }

    /// Scraps of a word, a number or a sign are got through, and nothing
    /// is made of no text.
    #[test]
    fn scraps_are_got_through() {
        assert_eq!(words().sayable(""), "");
        for text in [
            "-",
            "'",
            "a-",
            "-a",
            "a'",
            "--",
            "0-",
            "1/",
            "1:",
            "1.",
            "1,",
            "%",
            "C+",
            "C#",
            "<",
            "&",
            "a-1-",
            "1-2-3-4",
            "🙂API🙂",
            "ａ１％",
            "é",
            "ß",
            "\u{301}",
        ] {
            words().sayable(text);
        }
    }

    /// Every line of `code-words.txt` can be read: no word twice, sounds of
    /// the voice's own, and letters and words of small letters.
    #[test]
    fn the_words_of_code_are_well_formed() {
        let mut seen = std::collections::HashSet::new();
        for line in CODE_WORDS.lines().filter(|l| !l.starts_with('#')) {
            let words: Vec<&str> = match (line.strip_prefix('*'), line.split_once(": ")) {
                (Some(letters), _) => letters.split_whitespace().collect(),
                (None, Some((word, said))) => {
                    assert!(said.split(' ').all(|w| !w.is_empty()), "{line}");
                    vec![word]
                }
                (None, None) => match line.split_once(' ') {
                    Some((word, sounds)) => {
                        assert!(sounds.chars().all(|s| SOUNDS.contains(s)), "{line}");
                        vec![word]
                    }
                    None => vec![],
                },
            };
            assert!(line.is_empty() || !words.is_empty(), "{line}");
            for word in words {
                assert!(word.bytes().all(|b| b.is_ascii_lowercase()), "{line}");
                assert!(seen.insert(word), "{word} twice");
            }
        }
    }

    /// A real model's lists: each sound is one of its symbols, no word of
    /// its own is taken, and every word `code-words.txt` leads to is there.
    /// Not pointed at one, it says so and passes.
    #[test]
    #[ignore = "needs CLEW_SPEAK_MODEL, Kokoro's folder"]
    fn a_real_models_lists_have_what_is_needed() {
        let Some(dir) = std::env::var_os("CLEW_SPEAK_MODEL") else {
            eprintln!("skipped: CLEW_SPEAK_MODEL is not set");
            return;
        };
        let dir = Path::new(&dir);
        let words = Words::read(dir).unwrap();
        let tokens = std::fs::read_to_string(dir.join("tokens.txt")).unwrap();
        for sound in SOUNDS.chars() {
            let line = format!("{sound} ");
            assert!(tokens.lines().any(|l| l.starts_with(&line)), "{sound}");
            assert_eq!(words.listed(&sound_word(sound).unwrap()), None);
        }
        for letter in 'a'..='z' {
            assert!(words.listed(&letter.to_string()).is_some(), "{letter}");
        }
        for word in words.own.keys() {
            assert!(words.known(word).is_some(), "{word}");
        }
    }
}
