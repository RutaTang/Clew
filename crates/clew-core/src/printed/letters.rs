//! A text as its letters and digits alone, in a form that its source and its
//! print have in common.

use std::ops::Range;

/// A text's letters, in lower case and without their accents, each with
/// where it came from: a byte of a file, a word of a page.
#[derive(Default)]
pub struct Letters {
    letters: Vec<char>,
    from: Vec<u32>,
    /// For each letter, what it and those after it read as ([`Letters::gram`])
    /// and which letter it is: in order, to be looked up in.
    grams: Vec<(u32, u32)>,
    /// Where each file they are of ends, for letters of more than one.
    ends: Vec<u32>,
}

/// How much text a gram is of, a Latin letter being 2: enough to say where in
/// a text it stands, or at one of how few places; as little as that, since
/// any letter that differs between two texts spoils the grams it is in.
const GRAM: u32 = 18;

/// What one letter counts for: an ideogram says as much as a short word.
pub(super) fn weight(letter: char) -> u32 {
    match letter {
        '\u{3400}'..='\u{9FFF}' | '\u{20000}'..='\u{3FFFF}' => 5,
        '\u{3040}'..='\u{30FF}' | '\u{AC00}'..='\u{D7AF}' => 4,
        _ => 2,
    }
}

/// Whether `letter` is one of those a word is made of, not a word itself.
pub(super) fn is_small(letter: char) -> bool {
    weight(letter) == 2
}

impl Letters {
    pub fn len(&self) -> usize {
        self.letters.len()
    }

    pub fn is_empty(&self) -> bool {
        self.letters.is_empty()
    }

    pub(super) fn get(&self, range: Range<usize>) -> &[char] {
        &self.letters[range]
    }

    /// Where letter `at` came from.
    pub(super) fn from(&self, at: usize) -> u32 {
        self.from[at]
    }

    /// The first letter of `range` that came from `from`, or from after it:
    /// the end of `range` if none did.
    pub(super) fn at_or_after(&self, range: &Range<usize>, from: u32) -> usize {
        range.start + self.from[range.clone()].partition_point(|&f| f < from)
    }

    pub(super) fn letter(&self, at: usize) -> char {
        self.letters[at]
    }

    /// The letters after these are another file's.
    pub(super) fn end_file(&mut self) {
        self.ends.push(self.letters.len() as u32);
    }

    /// The letters of the file that letter `at` is of.
    pub(super) fn file(&self, at: usize) -> Range<usize> {
        let after = self.ends.partition_point(|&end| end as usize <= at);
        let begun = after.checked_sub(1).map_or(0, |i| self.ends[i] as usize);
        begun..self.ends.get(after).map_or(self.len(), |&end| end as usize)
    }

    /// The letters of `range` without its numbers, each with which of these
    /// it is.
    pub(super) fn unnumbered(&self, range: Range<usize>) -> Letters {
        let mut out = Letters::default();
        for at in range {
            if !self.letters[at].is_numeric() {
                out.letters.push(self.letters[at]);
                out.from.push(at as u32);
            }
        }
        out
    }

    /// Those of `other`, after these.
    pub(super) fn append(&mut self, other: Letters) {
        self.letters.extend(other.letters);
        self.from.extend(other.from);
    }

    /// The letters of `text`, which begins at `from` of where it came from.
    pub(crate) fn push_text(&mut self, text: &str, from: usize) {
        for (at, letter) in text.char_indices() {
            self.push(letter, (from + at) as u32);
        }
    }

    /// The letters of a word of a page, all from `word`.
    pub(super) fn push_word(&mut self, text: &str, word: u32) {
        for letter in text.chars() {
            self.push(letter, word);
        }
    }

    pub(crate) fn push(&mut self, letter: char, from: u32) {
        if letter.is_ascii() {
            if letter.is_ascii_alphanumeric() {
                self.letters.push(letter.to_ascii_lowercase());
                self.from.push(from);
            }
            return;
        }
        // (An ideogram is itself, most often; a few are drawn as another.)
        if matches!(letter, '\u{3400}'..='\u{9FFF}') {
            self.letters.push(letter);
            self.from.push(from);
            return;
        }
        unicode_normalization::char::decompose_compatible(letter, |part| {
            for part in part.to_lowercase() {
                let plain: &str = match part {
                    'ß' => "ss",
                    'æ' => "ae",
                    'œ' => "oe",
                    'ø' => "o",
                    'ł' => "l",
                    'đ' | 'ð' => "d",
                    'þ' => "th",
                    'ı' => "i",
                    'ȷ' => "j",
                    'ς' => "σ",
                    _ if part.is_alphanumeric() => {
                        self.letters.push(part);
                        self.from.push(from);
                        continue;
                    }
                    _ => continue,
                };
                for letter in plain.chars() {
                    self.letters.push(letter);
                    self.from.push(from);
                }
            }
        });
    }

    /// What letter `at` and those after it, up to `end`, read as: a number
    /// for enough of them to be told from others. `None` where there are too
    /// few.
    pub(super) fn gram(&self, at: usize, end: usize) -> Option<u32> {
        let mut read: u32 = 0x9E37_79B9;
        let mut long = 0;
        for &letter in &self.letters[at..end] {
            read = (read.rotate_left(5) ^ letter as u32).wrapping_mul(0x517C_C1B7);
            long += weight(letter);
            if long >= GRAM {
                return Some(read ^ (read >> 15));
            }
        }
        None
    }

    /// Makes the letters ready to be looked up in: all of them are there.
    pub(super) fn index(&mut self) {
        let all = self.letters.len();
        let mut grams = Vec::with_capacity(all);
        grams.extend((0..all).filter_map(|at| Some((self.gram(at, all)?, at as u32))));
        grams.sort_unstable();
        self.grams = grams;
    }

    /// How many of the letters `window` read on as some letter of `to` does
    /// that is no further than `reach` from `there`.
    pub(super) fn shared(
        &self,
        window: &Range<usize>,
        to: &Letters,
        there: usize,
        reach: usize,
    ) -> usize {
        let near = there.saturating_sub(reach) as u32..(there + reach) as u32;
        let is_shared = |&at: &usize| {
            let Some(gram) = self.gram(at, window.end) else {
                return false;
            };
            let places = to.reading(gram);
            let next = places.partition_point(|&(_, place)| place < near.start);
            places.get(next).is_some_and(|(_, place)| *place < near.end)
        };
        window.clone().filter(is_shared).count()
    }

    /// The letters that read as `gram` from there on.
    pub(super) fn reading(&self, gram: u32) -> &[(u32, u32)] {
        let begun = self.grams.partition_point(|&(g, _)| g < gram);
        let long = self.grams[begun..].partition_point(|&(g, _)| g == gram);
        &self.grams[begun..begun + long]
    }
}
