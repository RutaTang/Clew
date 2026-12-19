//! Where the words of a document's source stand in what is printed of it, and
//! back: a PDF beside the LaTeX or Typst it is made of, each followed by the
//! other.
//!
//! They are told by the words themselves, not by what a compiler notes down
//! (SyncTeX's file): Typst writes no such file; one made without it, or
//! elsewhere, has none either; and the source may have been written on since
//! the PDF was made. Both texts are read as their letters and digits alone
//! ([`Letters`]), which is what they have in common — of a command, a sign, a
//! space, a word divided at a line's end, the one knows nothing of what the
//! other has — and what stands around a letter in the one is looked for in
//! the other ([`find`]).

use std::cmp::Reverse;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::highlight::{self, Lang};
use crate::{latex, typst};

mod find;
mod letters;

#[cfg(test)]
mod tests;

use find::Found;
pub use letters::Letters;

/// The files a document is written in.
pub struct Source {
    files: Vec<File>,
    letters: Letters,
    /// The letters of its headings.
    headings: Vec<Range<u32>>,
    /// Them alone, one heading after another: what a table of contents is
    /// printed of. (Each is of the letter of `letters` it is.)
    contents: Letters,
}

/// A file a document is written in.
#[derive(Debug, Clone)]
pub struct Part {
    pub path: PathBuf,
    pub text: Arc<String>,
    /// The files it takes in, each by the line it does on, from 0.
    pub takes_in: Vec<(usize, PathBuf)>,
}

/// What a file is made of: told as its letters are read.
#[derive(Default)]
pub(crate) struct Shape {
    /// The letters of its sections' titles.
    pub headings: Vec<Range<u32>>,
    /// Its blocks, each from byte to byte and many in another: an
    /// environment, all that a function is given, a section.
    pub blocks: Vec<Range<u32>>,
}

impl Shape {
    /// Sections that begin at `starts`, one after another, the last of them
    /// up to `end`.
    pub fn sections(&mut self, starts: Vec<u32>, end: u32) {
        let ends = starts.iter().skip(1).copied().chain([end]);
        let sections = starts.iter().zip(ends);
        self.blocks.extend(sections.map(|(&start, end)| start..end));
    }
}

struct File {
    part: Part,
    /// The letters it has.
    letters: Range<usize>,
    /// Where each of its lines starts.
    lines: Vec<u32>,
    /// Its blocks ([`Shape::blocks`]).
    blocks: Vec<Range<u32>>,
}

impl File {
    /// The byte at a line and, on it, a column.
    fn byte(&self, (line, column): (usize, usize)) -> u32 {
        let line = self.lines.get(line).or(self.lines.last());
        line.unwrap_or(&0) + column as u32
    }

    /// The line of a byte, and where on it the byte is.
    fn line_of(&self, byte: u32) -> (usize, usize) {
        let line = self.lines.partition_point(|&start| start <= byte) - 1;
        (line, (byte - self.lines[line]) as usize)
    }

    fn line(&self, line: usize) -> &str {
        self.part.text.lines().nth(line).unwrap_or("")
    }
}

/// A place in a file: its line and, in bytes, its column, both from 0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    pub file: PathBuf,
    pub line: usize,
    pub column: usize,
}

impl Source {
    /// The document written in `parts`, in the order they are read in.
    pub fn new(parts: impl IntoIterator<Item = Part>) -> Source {
        let mut source = Source {
            files: Vec::new(),
            letters: Letters::default(),
            headings: Vec::new(),
            contents: Letters::default(),
        };
        for part in parts {
            let begun = source.letters.len();
            let letters = &mut source.letters;
            let text = part.text.as_str();
            let shape = match highlight::detect(&part.path).and_then(Lang::from_key) {
                Some(Lang::Typst) => typst::letters(text, letters),
                Some(Lang::Latex | Lang::Bibtex) => latex::letters(text, letters),
                // A program it has a listing of, the data of a table.
                _ => {
                    letters.push_text(text, 0);
                    Shape::default()
                }
            };
            letters.end_file();
            source.headings.extend(shape.headings);
            let mut lines = vec![0];
            lines.extend(text.match_indices('\n').map(|(at, _)| at as u32 + 1));
            source.files.push(File {
                part,
                letters: begun..source.letters.len(),
                lines,
                blocks: shape.blocks,
            });
        }
        for heading in &source.headings {
            let heading = heading.start as usize..heading.end as usize;
            source.contents.append(source.letters.unnumbered(heading));
        }
        source.contents.index();
        source.letters.index();
        source
    }

    /// The text of `file`, as it is looked up in.
    pub fn text(&self, file: &Path) -> Option<&Arc<String>> {
        Some(&self.file(file)?.part.text)
    }

    /// The file called `path`.
    fn file(&self, path: &Path) -> Option<&File> {
        self.files.iter().find(|file| file.part.path == path)
    }

    /// The file letter `at` is written in.
    fn file_of(&self, at: usize) -> &File {
        let after = self.files.partition_point(|file| file.letters.end <= at);
        &self.files[after.min(self.files.len() - 1)]
    }

    /// The line letter `at` is written on, and its byte there.
    fn line_of(&self, at: usize) -> (usize, usize) {
        self.file_of(at).line_of(self.letters.from(at))
    }

    /// The letter a place in `file` is at, or the one nearest to it.
    fn letter_at(&self, file: &File, place: (usize, usize)) -> Option<usize> {
        let next = self.letters.at_or_after(&file.letters, file.byte(place));
        let within = |i: &usize| file.letters.contains(i);
        let either = [
            next.checked_sub(1).filter(within),
            Some(next).filter(within),
        ];
        let apart = |i: &usize| self.apart(file, place, *i);
        either
            .into_iter()
            .flatten()
            .min_by(|a, b| apart(a).total_cmp(&apart(b)))
    }

    /// The first letter of the file that is taken in on `line` of `file`,
    /// where that is all the line does.
    fn taken_in(&self, file: &File, line: usize) -> Option<usize> {
        let taken = file.part.takes_in.iter().filter(|(on, _)| *on == line);
        let first = taken
            .filter_map(|(_, path)| self.file(path))
            .find(|file| !file.letters.is_empty())?;
        let nearest = self.letter_at(file, (line, 0));
        let own = nearest.is_some_and(|at| self.line_of(at).0 == line);
        (!own).then_some(first.letters.start)
    }

    /// How far letter `at` is from a place in `file`: in lines, and what is
    /// outside of a block that the place is in — a picture, a slide, a
    /// section — further than all that is inside. A picture's code is of its
    /// own slide, not of the next, though that one begins right under it.
    fn apart(&self, file: &File, place: (usize, usize), at: usize) -> f32 {
        if !file.letters.contains(&at) {
            return f32::INFINITY;
        }
        let (from, to) = (file.byte(place), self.letters.from(at));
        let left = |block: &&Range<u32>| block.contains(&from) && !block.contains(&to);
        let left = file.blocks.iter().filter(left).count();
        left as f32 * 1000.0 + self.lines_apart(file, place, at)
    }

    /// Letters around a place in `file`, for what is printed of it where the
    /// nearest one says nothing: those its blocks begin and end with, and some
    /// a few lines on and back.
    fn beside(&self, file: &File, place: (usize, usize)) -> Vec<usize> {
        let from = file.byte(place);
        let held = file.blocks.iter().filter(|block| block.contains(&from));
        let ends = held.flat_map(|block| {
            let first = self.letters.at_or_after(&file.letters, block.start);
            let after = self.letters.at_or_after(&file.letters, block.end);
            [first, after.saturating_sub(1)]
                .into_iter()
                .filter(move |at| (first..after).contains(at))
        });
        let steps = BESIDE.into_iter().filter_map(|off| {
            let line = place.0.checked_add_signed(off)?;
            let line = Some(line).filter(|&line| line < file.lines.len())?;
            self.letter_at(file, (line, 0))
        });
        ends.chain(steps).collect()
    }

    /// Whether letter `at` is near enough to a place in `file` to be what is
    /// printed of it, where the two texts are `alike` there: the less they
    /// are, the nearer it has to be, and nearer by far where no block has
    /// both — the first words of a text are not those of its preamble.
    fn is_near(&self, file: &File, place: (usize, usize), at: usize, alike: f32) -> bool {
        let (from, to) = (file.byte(place), self.letters.from(at));
        let both = |block: &Range<u32>| block.contains(&from) && block.contains(&to);
        let far = match file.blocks.iter().any(both) {
            true => FAR_LINES,
            false => FAR_LINES / 5.0,
        };
        self.lines_apart(file, place, at) < far * alike * alike
    }

    /// How many lines letter `at` is from a place in `file`, and on one line
    /// how far along it. A line with no letter is nearer to what comes after
    /// it — a picture to its caption, a table to its rows — but for one that
    /// ends something (`\end{proof}`, a brace), which is of what it ends.
    fn lines_apart(&self, file: &File, (line, column): (usize, usize), at: usize) -> f32 {
        let (its, letter) = self.line_of(at);
        if its == line {
            return letter.abs_diff(column) as f32 / 1000.0;
        }
        let ends = file.line(line).trim_start();
        let ends = ends.starts_with("\\end") || ends.starts_with(['}', ']', ')']);
        let side = if ends == (its < line) { 0.0 } else { 6.5 };
        its.abs_diff(line) as f32 + side
    }

    /// The word letter `at` is of: its first letter.
    fn word_of(&self, at: usize) -> usize {
        let file = self.file_of(at);
        let mut at = at;
        // (An ideogram is a word itself.)
        while at > file.letters.start && letters::is_small(self.letters.letter(at)) {
            let between = self.letters.from(at - 1) as usize..self.letters.from(at) as usize;
            let (before, letter) = (at - 1, self.letters.letter(at - 1));
            let joined = file.part.text[between].chars().nth(1).is_none();
            if !(joined && letters::is_small(letter)) {
                break;
            }
            at = before;
        }
        at
    }

    fn is_heading(&self, at: usize) -> bool {
        let at = at as u32;
        let after = self.headings.partition_point(|h| h.start <= at);
        after > 0 && self.headings[after - 1].contains(&at)
    }
}

/// A rectangle of a page, its sides from 0 to 1: from the page's left and
/// its top, as it is read.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Place {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Place {
    fn middle(&self) -> (f32, f32) {
        (
            (self.left + self.right) / 2.0,
            (self.top + self.bottom) / 2.0,
        )
    }

    /// Both of them, and what is between.
    pub fn with(self, other: Place) -> Place {
        Place {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }
}

/// A word of a page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Word {
    pub page: u32,
    pub place: Place,
}

/// What is printed of a document: the words of its pages, in the order they
/// are read.
#[derive(Default)]
pub struct Print {
    words: Vec<Word>,
    letters: Letters,
}

impl Print {
    /// `words`, each with its text.
    pub fn new<'a>(words: impl IntoIterator<Item = (Word, &'a str)>) -> Print {
        let mut print = Print::default();
        for (word, text) in words {
            print.letters.push_word(text, print.words.len() as u32);
            print.words.push(word);
        }
        print.letters.index();
        print
    }

    pub fn words(&self) -> &[Word] {
        &self.words
    }

    /// The word of letter `at`.
    fn word_of(&self, at: usize) -> usize {
        self.letters.from(at) as usize
    }

    /// A letter of `word`, or of the nearest word that has one.
    fn letter_of(&self, word: usize) -> Option<usize> {
        let all = 0..self.letters.len();
        let next = self.letters.at_or_after(&all, word as u32);
        let before = next.checked_sub(1);
        let next = Some(next).filter(|i| all.contains(i));
        let to = self.words.get(word)?;
        next.into_iter()
            .chain(before)
            .min_by(|a, b| self.apart(to, *a).total_cmp(&self.apart(to, *b)))
    }

    /// How far the word of letter `at` is from `from`, as a reader sees it:
    /// along its line before any other line.
    fn apart(&self, from: &Word, at: usize) -> f32 {
        let word = &self.words[self.word_of(at)];
        let pages = word.page.abs_diff(from.page) as f32;
        let ((x, y), (to_x, to_y)) = (from.place.middle(), word.place.middle());
        // (A word with a mark over it stands a little higher.)
        let lines = ((y - to_y).abs() - 0.004).max(0.0);
        pages * 1000.0 + lines * 100.0 + (x - to_x).abs()
    }

    /// The words of `page`.
    fn on(&self, page: u32) -> Range<usize> {
        let begun = self.words.partition_point(|w| w.page < page);
        begun..self.words.partition_point(|w| w.page <= page)
    }

    /// The word at a point of `page`, or the nearest one; `None` for a point
    /// outside of its text, in the page's margins.
    pub fn word_at(&self, page: u32, x: f32, y: f32) -> Option<usize> {
        let places = self.words[self.on(page)].iter().map(|w| w.place);
        let text = places.reduce(|text, place| text.with(place))?;
        // (A little beside the text is at its line's start or end.)
        let (beside, over) = (0.02, 0.012);
        let within = (text.left - beside..=text.right + beside).contains(&x)
            && (text.top - over..=text.bottom + over).contains(&y);
        within.then(|| self.word_near(page, x, y)).flatten()
    }

    /// The word nearest to a point of `page`; `None` for a page with none.
    pub fn word_near(&self, page: u32, x: f32, y: f32) -> Option<usize> {
        let on = self.on(page);
        let out = |from: f32, to: f32, at: f32| (from - at).max(at - to).max(0.0);
        let apart = |w: &Word| {
            let across = out(w.place.left, w.place.right, x);
            let down = out(w.place.top, w.place.bottom, y);
            // Those on the line pointed at first, however far along it.
            down * 8.0 + across
        };
        let near = |a: &usize, b: &usize| {
            let (a, b) = (&self.words[*a], &self.words[*b]);
            apart(a).total_cmp(&apart(b))
        };
        on.min_by(near)
    }

    /// The line `word` is printed on: what is read with it at its height.
    pub fn line_of(&self, word: usize) -> Place {
        let of = self.words[word];
        let (_, middle) = of.place.middle();
        let on_it = |w: &Word| {
            let (_, its) = w.place.middle();
            w.page == of.page
                && ((of.place.top..=of.place.bottom).contains(&its)
                    || (w.place.top..=w.place.bottom).contains(&middle))
        };
        let mut line = of.place;
        // Left of it, each before the last, and right of it, each after: a
        // word at its height in the next column is read on another line.
        let mut edge = of.place.left;
        for w in self.words[..word].iter().rev() {
            if !on_it(w) || w.place.right > edge + 0.004 {
                break;
            }
            edge = w.place.left;
            line = line.with(w.place);
        }
        let mut edge = of.place.right;
        for w in &self.words[word + 1..] {
            if !on_it(w) || w.place.left < edge - 0.004 {
                break;
            }
            edge = w.place.right;
            line = line.with(w.place);
        }
        line
    }
}

/// Where `word` of `print` is written in `source`. Of places as likely as one
/// another, the one `near` says is nearest.
pub fn written(
    print: &Print,
    word: usize,
    source: &Source,
    near: Option<(&Path, usize)>,
) -> Option<Written> {
    let found = looked_up(print, word, source, near)?;
    let at = source.word_of(found.at);
    let (line, column) = source.line_of(at);
    Some(Written {
        file: source.file_of(at).part.path.clone(),
        line,
        column,
    })
}

fn looked_up(
    print: &Print,
    word: usize,
    source: &Source,
    near: Option<(&Path, usize)>,
) -> Option<Found> {
    let at = print.letter_of(word)?;
    let of = print.words[print.word_of(at)];
    let apart = |a: usize| print.apart(&of, a);
    let rank = |found: &Found| {
        let heading = !source.is_heading(found.at);
        let file = source.file_of(found.at);
        let away = match near {
            Some((path, line)) if path == file.part.path => {
                source.line_of(found.at).0.abs_diff(line)
            }
            _ => usize::MAX,
        };
        (heading, away)
    };
    let all = 0..print.letters.len();
    let in_text = find::counterpart((&print.letters, &all), at, &source.letters, &apart, &rank);
    // A line of a table of contents has its heading's words and, around them,
    // those of its other lines: no part of the text has them together, but
    // the headings, one after another. (So is a page's head its chapter's
    // title: of those called the same, the one last begun there.)
    let around = at.saturating_sub(CONTENTS)..(at + CONTENTS).min(print.letters.len());
    let line = print.letters.unnumbered(around);
    let in_line = |i: &usize| apart(line.from(*i) as usize);
    let nearest = (0..line.len()).min_by(|a, b| in_line(a).total_cmp(&in_line(b)));
    let in_contents = nearest.and_then(|at| {
        let apart = |i: usize| in_line(&i);
        let rank = |found: &Found| {
            let heading = source.contents.from(found.at) as usize;
            let here = in_text.as_ref().map_or(0, |text| text.at);
            (heading > here, heading.abs_diff(here))
        };
        let all = 0..line.len();
        let found = find::counterpart((&line, &all), at, &source.contents, &apart, &rank)?;
        let itself = found.of == at;
        let found = Found {
            at: source.contents.from(found.at) as usize,
            of: line.from(found.of) as usize,
            alike: found.alike,
        };
        Some((found, itself))
    });
    let likeliest = match (in_text, in_contents) {
        (Some(text), Some((heading, itself))) => {
            let only = itself && text.of != at;
            match only || heading.alike > text.alike {
                true => heading,
                false => text,
            }
        }
        (text, heading) => text.or(heading.map(|(found, _)| found))?,
    };
    // What is nowhere in the source is nothing's: a page that the class of a
    // thesis writes, the index.
    (apart(likeliest.of) < FAR).then_some(likeliest)
}

/// How many letters either side of one are looked at for a table of contents.
const CONTENTS: usize = 300;

/// How far from a word of a page the nearest one that the source has may be:
/// a third of the page ([`Print::apart`]).
const FAR: f32 = 33.0;

/// The word that is printed of the text at `line` and `column` of `file`. Of
/// places as likely as one another, the one nearest page `near`.
pub fn printed(
    source: &Source,
    (file, line, column): (&Path, usize, usize),
    print: &Print,
    near: f32,
) -> Option<usize> {
    let found = looked_for(source, (file, line, column), print, near)?;
    Some(print.word_of(found.at))
}

fn looked_for(
    source: &Source,
    (file, line, column): (&Path, usize, usize),
    print: &Print,
    near: f32,
) -> Option<Found> {
    let mut file = source.file(file)?;
    let mut place = (line, column);
    if let Some(first) = source.taken_in(file, line) {
        (file, place) = (source.file_of(first), source.line_of(first));
    }
    // (What takes it in is not looked through without end.)
    for _ in 0..4 {
        if let Some(found) = printed_in(source, file, place, print, near) {
            return Some(found);
        }
        // A file that is all code — a picture's — is printed where another
        // takes it in: by its caption there.
        let takes = |by: &&File| by.part.takes_in.iter().any(|(_, to)| *to == file.part.path);
        let by = source.files.iter().find(takes)?;
        let (on, _) = by
            .part
            .takes_in
            .iter()
            .find(|(_, to)| *to == file.part.path)?;
        (file, place) = (by, (*on, 0));
    }
    None
}

fn printed_in(
    source: &Source,
    file: &File,
    place: (usize, usize),
    print: &Print,
    near: f32,
) -> Option<Found> {
    let apart = |a: usize| source.apart(file, place, a);
    let from = (&source.letters, &file.letters);
    let rank = |heading: bool, found: &Found| {
        let place = print.words[print.word_of(found.at)];
        let (_, down) = place.place.middle();
        // A heading is printed larger where it stands than where a table of
        // contents has it, or the head of a page.
        let tall = (place.place.bottom - place.place.top) * 1000.0;
        let tall = if heading { tall as usize } else { 0 };
        let away = (place.page as f32 + down - near).abs() * 1000.0;
        (Reverse(tall), away as usize)
    };
    let look = |at: usize| {
        let heading = source.is_heading(at);
        let rank = |found: &Found| rank(heading, found);
        find::counterpart(from, at, &print.letters, &apart, &rank)
    };
    let itself = source.letter_at(file, place);
    if let Some(found) = itself.and_then(look)
        && source.is_near(file, place, found.of, found.alike)
    {
        return Some(found);
    }
    // All around it is code: a picture's, what a table is set with. It is
    // printed where the nearest to it is that is told without a doubt: its
    // caption, its slide's title. (Its own text, if it has any, may be
    // printed in another order.)
    let mut beside = source.beside(file, place);
    beside.sort_by(|a, b| apart(*a).total_cmp(&apart(*b)));
    beside.dedup();
    let near = |at: usize| source.is_near(file, place, at, 1.0);
    beside
        .into_iter()
        .filter(|&at| Some(at) != itself && near(at))
        .filter_map(look)
        .find(|found| found.alike >= find::SURE && near(found.of))
}

/// How many lines from a place in a file the nearest one that is printed may
/// be: the code of a picture goes on for as long.
const FAR_LINES: f32 = 60.0;

/// How many lines on from a place, and back, text that is printed is looked
/// for when there is none at the place.
const BESIDE: [isize; 6] = [8, -8, 24, -24, 48, -48];
