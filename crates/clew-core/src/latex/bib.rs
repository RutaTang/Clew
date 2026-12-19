//! A BibTeX file: its works, each by its key.

use std::ops::Range;

use crate::passages::{Document, Names, Passage, Reference, kind};

/// What a `.bib` file's `@…{…}` is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Record {
    /// The bytes of its type, without the `@`: `article`.
    pub of: Range<usize>,
    /// Of its key; empty for a `@string`, a `@comment`, a `@preamble`.
    pub key: Range<usize>,
    /// Its fields: the bytes of each name, and of what it is given, with
    /// the braces or quotes around it.
    pub fields: Vec<(Range<usize>, Range<usize>)>,
    pub start: usize,
    pub end: usize,
}

/// The records of `source`, in order. One whose brace is never closed ends
/// where the next begins at the start of a line.
pub(super) fn records(source: &str) -> Vec<Record> {
    let bytes = source.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(n) = source[at..].find('@') {
        let start = at + n;
        let of = start + 1..word_end(bytes, start + 1);
        let open = past_spaces(bytes, of.end);
        if of.is_empty() || !matches!(bytes.get(open), Some(b'{' | b'(')) {
            at = start + 1;
            continue;
        }
        let end = record_end(bytes, open);
        let mut record = Record {
            of: of.clone(),
            key: open + 1..open + 1,
            fields: Vec::new(),
            start,
            end,
        };
        let inner = end.saturating_sub(usize::from(
            end > open + 1 && matches!(bytes[end - 1], b'}' | b')'),
        ));
        match source[of].to_ascii_lowercase().as_str() {
            "comment" | "preamble" => {}
            "string" => fields(source, open + 1, inner, &mut record.fields),
            _ => {
                let from = past_spaces(bytes, open + 1);
                let length = source[from..inner.max(from)]
                    .find([',', '\n', '=', '}'])
                    .unwrap_or(inner.max(from) - from);
                let key = source[from..from + length].trim_end();
                record.key = from..from + key.len();
                fields(source, from + length, inner, &mut record.fields);
            }
        }
        at = end.max(start + 1);
        out.push(record);
    }
    out
}

fn word_end(bytes: &[u8], at: usize) -> usize {
    at + bytes[at.min(bytes.len())..]
        .iter()
        .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'+' | b':'))
        .count()
}

fn past_spaces(bytes: &[u8], at: usize) -> usize {
    at + bytes[at.min(bytes.len())..]
        .iter()
        .take_while(|b| b.is_ascii_whitespace())
        .count()
}

/// The byte after the record whose brace opens at `open`.
fn record_end(bytes: &[u8], open: usize) -> usize {
    let mut depth = 0usize;
    let mut at = open;
    while at < bytes.len() {
        match bytes[at] {
            b'\\' => at += 1,
            b'{' | b'(' if at == open => depth = 1,
            b'{' => depth += 1,
            b'}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return at + 1;
                }
            }
            b')' if depth == 1 && bytes[open] == b'(' => return at + 1,
            // Another one begins: this one's brace was left out.
            b'@' if at > 0 && bytes[at - 1] == b'\n' => {
                let word = word_end(bytes, at + 1);
                if word > at + 1 && bytes.get(past_spaces(bytes, word)) == Some(&b'{') {
                    return at;
                }
            }
            _ => {}
        }
        at += 1;
    }
    bytes.len()
}

/// The fields written in `from..to`: `title = {…}`, `year = 1984`, parts
/// joined by `#`.
fn fields(source: &str, from: usize, to: usize, out: &mut Vec<(Range<usize>, Range<usize>)>) {
    let bytes = source.as_bytes();
    let mut at = from;
    while at < to {
        if bytes[at].is_ascii_whitespace() || bytes[at] == b',' {
            at += 1;
            continue;
        }
        let name = at..word_end(bytes, at).min(to);
        let equals = past_spaces(bytes, name.end);
        if name.is_empty() || equals >= to || bytes[equals] != b'=' {
            // Not a field: on to the next comma.
            at = source[at..to].find(',').map_or(to, |n| at + n + 1);
            continue;
        }
        let value = past_spaces(bytes, equals + 1).min(to);
        let end = value_end(bytes, value, to);
        out.push((name, value..end));
        at = end.max(value) + usize::from(end == value);
    }
}

/// Where the value that starts at `at` ends: at the comma after it, the
/// ones in its braces and quotes aside.
fn value_end(bytes: &[u8], at: usize, to: usize) -> usize {
    let mut depth = 0usize;
    let mut quoted = false;
    let mut i = at;
    while i < to {
        match bytes[i] {
            b'\\' => i += 1,
            b'{' => depth += 1,
            b'}' => depth = depth.saturating_sub(1),
            b'"' if depth == 0 => quoted = !quoted,
            b',' if depth == 0 && !quoted => break,
            _ => {}
        }
        i += 1;
    }
    let mut end = i.min(to);
    while end > at && bytes[end - 1].is_ascii_whitespace() {
        end -= 1;
    }
    end
}

/// A `.bib` file read as a document: each work a passage, by its key.
pub fn bibliography(source: &str) -> Document {
    let mut out = Document::default();
    for record in records(source) {
        if record.key.is_empty() {
            continue;
        }
        out.passages.push(Passage {
            kind: kind::WORK,
            name: source[record.key.clone()].to_string(),
            start: record.start,
            end: record.end,
            head: record.key.end,
            titled: false,
        });
        for (name, value) in &record.fields {
            let of = source[name.clone()].to_ascii_lowercase();
            if !matches!(of.as_str(), "crossref" | "xref" | "xdata") {
                continue;
            }
            let mut at = value.start;
            for name in source[value.clone()].split(',') {
                let bare = name.trim_matches(['{', '}', '"', ' ', '\n', '\t']);
                if !bare.is_empty() {
                    out.references.push(Reference {
                        names: Names::Work,
                        name: bare.to_string(),
                        at,
                        on: None,
                    });
                }
                at += name.len() + 1;
            }
        }
    }
    out
}

/// A work as a reader wants it told: what it is, by whom, where and when.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Entry {
    pub key: String,
    /// `article`, `book`.
    pub of: String,
    pub title: String,
    /// Its authors' names, the given name first.
    pub authors: Vec<String>,
    /// The journal, the book, the publisher, the school.
    pub venue: String,
    pub year: String,
    pub doi: String,
    pub url: String,
    /// 1-based.
    pub line: usize,
}

/// The works of `source`, a `.bib` file.
pub fn entries(source: &str) -> Vec<Entry> {
    let lines = crate::passages::Lines::of(source);
    let records = records(source);
    // What each `@string` stands for.
    let strings: std::collections::HashMap<String, String> = records
        .iter()
        .filter(|r| r.key.is_empty())
        .flat_map(|r| &r.fields)
        .map(|(name, value)| {
            let name = source[name.clone()].to_ascii_lowercase();
            (name, unquoted(&source[value.clone()]).to_string())
        })
        .collect();
    records
        .iter()
        .filter(|r| !r.key.is_empty())
        .map(|record| {
            let raw = |names: &[&str]| -> String {
                let found = names.iter().find_map(|wanted| {
                    record
                        .fields
                        .iter()
                        .find(|(name, _)| source[name.clone()].eq_ignore_ascii_case(wanted))
                });
                let Some((_, value)) = found else {
                    return String::new();
                };
                let value = &source[value.clone()];
                match strings.get(&value.trim().to_ascii_lowercase()) {
                    Some(stands_for) => stands_for.clone(),
                    None => unquoted(value).to_string(),
                }
            };
            let text = |names: &[&str]| super::plain_text(&raw(names));
            let year = {
                let year = text(&["year", "date"]);
                year.get(..4)
                    .filter(|y| y.bytes().all(|b| b.is_ascii_digit()))
                    .map_or(year.clone(), str::to_string)
            };
            let authors = match raw(&["author"]) {
                author if author.is_empty() => raw(&["editor"]),
                author => author,
            };
            Entry {
                key: source[record.key.clone()].to_string(),
                of: source[record.of.clone()].to_ascii_lowercase(),
                title: text(&["title"]),
                authors: names(&authors),
                venue: text(&[
                    "journal",
                    "journaltitle",
                    "booktitle",
                    "publisher",
                    "school",
                    "institution",
                    "howpublished",
                ]),
                year,
                doi: raw(&["doi"]),
                url: raw(&["url"]),
                line: lines.at(record.start),
            }
        })
        .collect()
}

/// A value without the braces or quotes around it.
fn unquoted(value: &str) -> &str {
    let value = value.trim();
    for (open, close) in [('{', '}'), ('"', '"')] {
        if let Some(inner) = value
            .strip_prefix(open)
            .and_then(|rest| rest.strip_suffix(close))
        {
            return inner.trim();
        }
    }
    value
}

/// The names `Knuth, Donald E. and Leslie Lamport` lists, each as it is
/// said: Donald E. Knuth.
fn names(authors: &str) -> Vec<String> {
    let text = authors.split_whitespace().collect::<Vec<_>>().join(" ");
    text.split(" and ")
        .map(|name| {
            let name = super::plain_text(name);
            match name.split_once(',') {
                Some((last, first)) if !first.contains(',') => {
                    format!("{} {}", first.trim(), last.trim())
                }
                // `King, Jr., Martin Luther`.
                Some((last, rest)) => {
                    let (junior, first) = rest.split_once(',').unwrap_or(("", rest));
                    format!("{} {}, {}", first.trim(), last.trim(), junior.trim())
                }
                None => name,
            }
        })
        .filter(|name| !name.is_empty())
        .collect()
}
