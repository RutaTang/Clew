//! How a word no list has is said: read as its letters are read in English.
//!
//! A name (Pichilli, tavily) is the last thing left once the known words
//! are found ([`crate::words`]). Its letters are gone through from the
//! left, each by the first rule that fits them where they stand, in the
//! manner of the US Navy's letter-to-sound rules (Elovitz and others, NRL
//! Report 7948, 1976): a guess a listener can follow, where the alternative
//! is silence.

/// What a rule asks of the letters beside its own, in a pattern:
///
/// - `#` a vowel, `^` a consonant, `:` any number of consonants, none too
/// - `+` one of `e`, `i`, `y`, which soften a `c` or `g`
/// - `_` the word's edge
/// - a letter, itself
type Rule = (&'static str, &'static str, &'static str, &'static str);

/// The rules, by the letter they begin with: what stands before, the
/// letters read, what stands after, and their sounds. The first that fits
/// is the one used.
const RULES: &[Rule] = &[
    // a
    ("_", "a", "_", "ə"),
    ("", "augh", "", "ɔ"),
    ("", "ation", "", "Aʃən"),
    ("", "aigh", "", "A"),
    ("", "ain", "", "An"),
    ("", "air", "", "ɛɹ"),
    ("", "are", "_", "ɛɹ"),
    ("", "arr", "", "æɹ"),
    ("#:", "ar", "_", "əɹ"),
    ("", "ar", "", "ɑɹ"),
    ("", "all", "", "ɔl"),
    ("", "alk", "", "ɔk"),
    ("#:", "ally", "_", "əli"),
    ("#:", "al", "_", "ᵊl"),
    ("#:", "able", "_", "əbᵊl"),
    ("#:", "age", "_", "ɪʤ"),
    ("#:", "ate", "_", "ˌAt"),
    ("", "ai", "", "A"),
    ("", "ay", "", "A"),
    ("", "au", "", "ɔ"),
    ("", "aw", "", "ɔ"),
    ("", "ax", "", "æks"),
    ("w", "a", "", "ɑ"),
    ("", "a", "^e_", "A"),
    ("", "a", "^ing", "A"),
    ("", "a", "ste_", "A"),
    ("", "a", "_", "ə"),
    ("", "a", "", "æ"),
    // b
    ("m", "b", "_", ""),
    ("", "bb", "", "b"),
    ("", "b", "", "b"),
    // c
    ("", "chr", "", "kɹ"),
    ("", "ch", "", "ʧ"),
    ("s", "c", "+", ""),
    ("", "ck", "", "k"),
    ("", "cc", "+", "ks"),
    ("", "cc", "", "k"),
    ("", "ci", "a", "ʃ"),
    ("", "ci", "o", "ʃ"),
    ("", "c", "+", "s"),
    ("", "c", "", "k"),
    // d
    ("", "dge", "", "ʤ"),
    ("", "dd", "", "d"),
    ("", "d", "", "d"),
    // e
    ("#:", "e", "_", ""),
    (":", "e", "_", "i"),
    ("", "eau", "", "O"),
    ("", "ear", "", "ɪɹ"),
    ("", "ea", "", "i"),
    ("", "eer", "", "ɪɹ"),
    ("", "ee", "", "i"),
    ("", "eigh", "", "A"),
    ("", "ei", "", "i"),
    ("", "eu", "", "ju"),
    ("", "ew", "", "u"),
    ("", "ey", "_", "i"),
    ("", "ey", "", "A"),
    ("#:", "er", "", "əɹ"),
    ("", "ere", "_", "ɪɹ"),
    ("", "err", "", "ɛɹ"),
    ("", "er", "#", "ɛɹ"),
    ("", "er", "", "ɜɹ"),
    ("#:", "el", "_", "ᵊl"),
    ("#:", "en", "_", "ən"),
    ("#:", "es", "_", "z"),
    ("", "e", "^e_", "i"),
    ("_:", "e", "o", "i"),
    ("", "e", "", "ɛ"),
    // f
    ("", "ff", "", "f"),
    ("", "f", "", "f"),
    // g
    ("_", "gn", "", "n"),
    ("", "gh", "_", ""),
    ("", "gh", "t", ""),
    ("", "gh", "", "ɡ"),
    ("", "gue", "_", "ɡ"),
    ("", "gg", "", "ɡ"),
    ("_", "g", "i", "ɡ"),
    ("_", "g", "e", "ʤ"),
    ("n", "g", "_", ""),
    ("", "g", "e", "ʤ"),
    ("", "g", "y", "ʤ"),
    ("", "g", "i^#", "ʤ"),
    ("", "g", "", "ɡ"),
    // h
    ("", "h", "#", "h"),
    ("", "h", "y", "h"),
    ("", "h", "", ""),
    // i
    ("", "igh", "", "I"),
    ("", "ign", "_", "In"),
    ("", "ique", "_", "ik"),
    ("", "ism", "_", "ɪzᵊm"),
    ("", "ify", "_", "ɪfˌI"),
    ("", "ize", "", "ˌIz"),
    ("", "ise", "_", "ˌIz"),
    ("", "ive", "_", "ɪv"),
    ("#:", "ine", "_", "in"),
    ("#:", "ite", "_", "ˌIt"),
    ("", "ier", "_", "iəɹ"),
    ("", "ied", "_", "id"),
    ("", "ies", "_", "iz"),
    ("", "ie", "", "i"),
    ("", "ir", "#", "ɪɹ"),
    ("", "ir", "", "ɜɹ"),
    ("_:", "i", "_", "I"),
    ("", "i", "_", "i"),
    ("", "i", "^e_", "I"),
    ("_:", "i", "o", "I"),
    ("_:", "i", "a", "I"),
    ("", "i", "a", "i"),
    ("", "i", "o", "i"),
    ("", "i", "u", "i"),
    ("", "i", "", "ɪ"),
    // j
    ("", "j", "", "ʤ"),
    // k
    ("_", "kn", "", "n"),
    ("", "kk", "", "k"),
    ("", "kh", "", "k"),
    ("", "k", "", "k"),
    // l
    ("^", "le", "_", "ᵊl"),
    ("^", "les", "_", "ᵊlz"),
    ("", "ll", "", "l"),
    ("", "l", "", "l"),
    // m
    ("", "mm", "", "m"),
    ("", "m", "", "m"),
    // n
    ("", "ng", "_", "ŋ"),
    ("", "ng", "^", "ŋ"),
    ("", "ng", "#", "ŋɡ"),
    ("", "nk", "", "ŋk"),
    ("", "nn", "", "n"),
    ("", "n", "", "n"),
    // o
    ("", "ous", "_", "əs"),
    ("", "ough", "t", "ɔ"),
    ("", "ough", "", "O"),
    ("", "ould", "", "ʊd"),
    ("", "our", "", "ɔɹ"),
    ("", "oul", "", "Ol"),
    ("", "oup", "", "up"),
    ("", "ou", "", "W"),
    ("", "oor", "", "ɔɹ"),
    ("", "ook", "", "ʊk"),
    ("", "oo", "", "u"),
    ("", "oar", "", "ɔɹ"),
    ("", "oa", "", "O"),
    ("", "oe", "_", "O"),
    ("", "oi", "", "Y"),
    ("", "oy", "", "Y"),
    ("", "ow", "_", "O"),
    ("", "own", "_", "Wn"),
    ("", "ow", "", "W"),
    ("w", "or", "", "ɜɹ"),
    ("#:", "or", "_", "əɹ"),
    ("", "or", "", "ɔɹ"),
    ("#:", "on", "_", "ən"),
    ("", "old", "", "Old"),
    ("", "olk", "", "Ok"),
    ("", "o", "^e_", "O"),
    ("", "o", "_", "O"),
    ("", "o", "st_", "O"),
    ("", "o", "^#", "O"),
    ("", "o", "", "ɑ"),
    // p
    ("", "ph", "", "f"),
    ("_", "ps", "", "s"),
    ("", "pp", "", "p"),
    ("", "p", "", "p"),
    // q
    ("", "que", "_", "k"),
    ("", "qu", "", "kw"),
    ("", "q", "", "k"),
    // r
    ("_", "rh", "", "ɹ"),
    ("", "rr", "", "ɹ"),
    ("", "r", "", "ɹ"),
    // s
    ("", "sch", "", "sk"),
    ("", "sh", "", "ʃ"),
    ("#", "sion", "", "ʒən"),
    ("", "sion", "", "ʃən"),
    ("#", "sure", "", "ʒəɹ"),
    ("", "ss", "", "s"),
    ("#", "s", "e_", "z"),
    ("#", "s", "ing", "z"),
    ("u", "s", "_", "s"),
    ("i", "s", "_", "s"),
    ("#", "s", "_", "z"),
    ("b", "s", "_", "z"),
    ("d", "s", "_", "z"),
    ("g", "s", "_", "z"),
    ("l", "s", "_", "z"),
    ("m", "s", "_", "z"),
    ("n", "s", "_", "z"),
    ("r", "s", "_", "z"),
    ("#", "s", "m", "z"),
    ("", "s", "", "s"),
    // t
    ("", "tch", "", "ʧ"),
    ("", "tion", "", "ʃən"),
    ("", "tial", "", "ʃᵊl"),
    ("", "ture", "", "ʧəɹ"),
    ("", "th", "", "θ"),
    ("", "tt", "", "t"),
    ("", "t", "", "t"),
    // u
    ("", "ur", "#", "ʊɹ"),
    ("", "ur", "", "ɜɹ"),
    ("q", "u", "", "w"),
    ("g", "u", "#", ""),
    ("", "ui", "", "u"),
    ("", "ue", "_", "u"),
    ("_", "u", "^#", "ju"),
    ("", "u", "^e_", "u"),
    ("", "u", "^#", "u"),
    ("", "u", "_", "u"),
    ("", "u", "", "ʌ"),
    // v
    ("", "vv", "", "v"),
    ("", "v", "", "v"),
    // w
    ("_", "wr", "", "ɹ"),
    ("", "wh", "", "w"),
    ("", "w", "^", ""),
    ("", "w", "", "w"),
    // x
    ("_", "x", "", "z"),
    ("", "x", "", "ks"),
    // y
    ("_", "y", "#", "j"),
    ("_:", "y", "_", "I"),
    ("", "y", "_", "i"),
    ("_:", "y", "^#", "I"),
    ("#", "y", "#", "j"),
    ("", "y", "", "ɪ"),
    // z
    ("", "zz", "", "z"),
    ("", "z", "", "z"),
];

/// Endings that draw the stress to the vowel before them.
const DRAWS: &[&str] = &[
    "ion", "ic", "ics", "ity", "ian", "ify", "ical", "ia", "ious",
];

/// The vowels among the sounds: a stress goes before one.
const VOWELS: &str = "AIOQWYiuæɑɔəɛɜɪʊʌᵊᵻ";

/// The sounds `word`, in small letters of English, is read with.
pub fn sounds(word: &str) -> String {
    let letters = word.as_bytes();
    let mut said = String::new();
    let mut at = 0;
    while at < letters.len() {
        let rule = RULES.iter().find(|(before, read, after, _)| {
            letters[at..].starts_with(read.as_bytes())
                && ends(&letters[..at], before.as_bytes())
                && begins(&letters[at + read.len()..], after.as_bytes())
        });
        match rule {
            Some((_, read, _, sounds)) => {
                said.push_str(sounds);
                at += read.len();
            }
            // Not a letter of English: nothing to say for it.
            None => at += 1,
        }
    }
    stressed(word, &said)
}

fn vowel(letter: u8) -> bool {
    b"aeiouy".contains(&letter)
}

/// Whether what the sign `sign` stands for is `letter`.
fn fits(sign: u8, letter: u8) -> bool {
    match sign {
        b'#' => vowel(letter),
        b'^' => !vowel(letter),
        b'+' => b"eiy".contains(&letter),
        _ => sign == letter,
    }
}

/// Whether `letters` begin as `pattern` says.
fn begins(letters: &[u8], pattern: &[u8]) -> bool {
    match (pattern.split_first(), letters.split_first()) {
        (None, _) => true,
        (Some((b'_', _)), first) => first.is_none(),
        (Some((&sign, pattern)), Some((&letter, letters))) => {
            fits(sign, letter) && begins(letters, pattern)
        }
        (Some(_), None) => false,
    }
}

/// Whether `letters` end as `pattern` says.
fn ends(letters: &[u8], pattern: &[u8]) -> bool {
    match (pattern.split_last(), letters.split_last()) {
        (None, _) => true,
        (Some((b'_', _)), last) => last.is_none(),
        (Some((b':', pattern)), last) => {
            ends(letters, pattern)
                || last.is_some_and(|(&l, before)| {
                    !vowel(l) && ends(before, b":") && {
                        let run = letters.iter().rev().take_while(|l| !vowel(**l)).count();
                        (1..=run).any(|n| ends(&letters[..letters.len() - n], pattern))
                    }
                })
        }
        (Some((&sign, pattern)), Some((&letter, letters))) => {
            fits(sign, letter) && ends(letters, pattern)
        }
        (Some(_), None) => false,
    }
}

/// `said`, `word`'s sounds, with a stress: on its first vowel, on the third
/// from the end of a long word, or on the one an ending draws it to.
fn stressed(word: &str, said: &str) -> String {
    let vowels: Vec<usize> = said
        .char_indices()
        .filter(|&(_, c)| VOWELS.contains(c))
        .map(|(i, _)| i)
        .collect();
    let n = vowels.len();
    if n == 0 {
        return said.to_string();
    }
    let full = |at: &usize| !said[*at..].starts_with(['ə', 'ᵊ', 'ᵻ']);
    let wanted = if n > 2 && DRAWS.iter().any(|ending| word.ends_with(ending)) {
        let after = if word.ends_with("ity") || word.ends_with("ical") || word.ends_with("ify") {
            3
        } else {
            2
        };
        n.saturating_sub(after)
    } else {
        n.saturating_sub(3)
    };
    // Never on a vowel that is hardly said.
    let at = vowels[wanted..]
        .iter()
        .chain(&vowels)
        .find(|at| full(at))
        .unwrap_or(&vowels[wanted]);
    let (before, after) = said.split_at(*at);
    let before = before.strip_suffix('ˌ').unwrap_or(before);
    format!("{before}ˈ{after}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Names and words no list has, read as they are spelled.
    #[test]
    fn spelling_is_read_as_english() {
        for (word, said) in [
            ("tavily", "tˈævɪli"),
            ("mozilla", "mˈOzɪlə"),
            ("lorenzo", "lˈɔɹɛnzO"),
            ("knuth", "nˈʌθ"),
            ("phlegm", "flˈɛɡm"),
            ("barge", "bˈɑɹʤ"),
            ("nation", "nˈAʃən"),
            ("kinetic", "kɪnˈɛtɪk"),
            ("quiche", "kwˈɪʧ"),
            ("sky", "skˈI"),
        ] {
            assert_eq!(sounds(word), said, "{word}");
        }
    }

    /// Every letter is read, whatever is beside it, and only with sounds
    /// that have a word.
    #[test]
    fn every_letter_has_a_rule() {
        let list = crate::words::sounds_list();
        for (_, letters, _, said) in RULES {
            assert!(letters.bytes().all(|b| b.is_ascii_lowercase()), "{letters}");
            for sound in said.chars() {
                assert!(list.contains(&format!(" {sound}\n")), "{letters}: {sound}");
            }
        }
        for letter in b'a'..=b'z' {
            let bare = |r: &&Rule| r.0.is_empty() && r.1.as_bytes() == [letter] && r.2.is_empty();
            assert!(RULES.iter().any(|r| bare(&r)), "{}", letter as char);
        }
    }
}
