//! Logs as tables: when, how bad, and what was said — with the errors and
//! the warnings each in a table of their own, which is what a log of a
//! hundred thousand lines is opened for.
//!
//! A log is written however its program likes. What is read here is what
//! most of them agree on: a time near the line's start, a word for how bad
//! it is near that, and the rest the message; a line of JSON or of
//! `key=value` says the same by name.

use std::path::Path;

use serde_json::Value;

use crate::tables::{Cell, CellKind, MAX_CELLS, MAX_TEXT, Table};

/// Whether `path` names a log: `app.log`, and one put aside since
/// (`app.log.1`, `app.log.2024-01-02`).
pub fn is_log(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if name.ends_with(".log") {
        return true;
    }
    name.rsplit_once(".log.").is_some_and(|(_, rest)| {
        !rest.is_empty()
            && rest
                .chars()
                .all(|c| c.is_ascii_digit() || "-_T".contains(c))
    })
}

/// How bad a line says it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Level {
    Fine,
    Warning,
    Error,
}

impl Level {
    fn of(word: &str) -> Option<Level> {
        Some(match word.to_ascii_lowercase().as_str() {
            "trace" | "trc" | "verbose" | "debug" | "dbg" | "info" | "inf" | "information"
            | "notice" | "log" | "hint" | "success" => Level::Fine,
            "warn" | "warning" | "wrn" => Level::Warning,
            "error" | "err" | "fatal" | "ftl" | "critical" | "crit" | "severe" | "panic"
            | "emerg" | "alert" | "failure" => Level::Error,
            _ => return None,
        })
    }

    fn cell(self) -> CellKind {
        match self {
            Level::Fine => CellKind::Text,
            Level::Warning => CellKind::Warning,
            Level::Error => CellKind::Error,
        }
    }
}

/// A line of a log, taken apart. What it does not say is empty.
#[derive(Debug, Default, PartialEq)]
struct Line<'t> {
    time: &'t str,
    level: &'t str,
    /// The level's word, where the line has it as a number.
    named: Option<&'static str>,
    /// What is left of it, in the order it stands.
    message: String,
}

impl Line<'_> {
    fn level(&self) -> &str {
        self.named.unwrap_or(self.level)
    }

    fn is_bare(&self) -> bool {
        self.time.is_empty() && self.level().is_empty()
    }
}

/// The rows of a log.
#[derive(Debug, Clone)]
pub struct Log {
    pub all: Table,
    pub errors: Option<Table>,
    pub warnings: Option<Table>,
}

impl Log {
    pub fn tables(self) -> Vec<Table> {
        let filtered = [self.errors, self.warnings].into_iter().flatten();
        std::iter::once(self.all).chain(filtered).collect()
    }
}

/// `text`, the lines of a log after its first `before`: `None` where most
/// of them say neither when nor how bad, and the text says it better.
pub fn read(text: &str, before: usize) -> Option<Log> {
    const SAMPLE: usize = 400;
    let sample = || text.lines().filter(|line| !line.trim().is_empty());
    let (mut told, mut seen) = (0usize, 0usize);
    for line in sample().take(SAMPLE) {
        seen += 1;
        told += usize::from(!parse(line).is_bare());
    }
    // A fifth: an error's trace is many lines that say neither.
    if told == 0 || told * 5 < seen {
        return None;
    }
    let names = ["Time", "Level", "Message"];
    let mut all = Table::of_columns("All", &names);
    let mut errors = Table::of_columns("Errors", &names);
    let mut warnings = Table::of_columns("Warnings", &names);
    // What the lines under it, which say nothing of their own, are of.
    let mut under = Level::Fine;
    let (mut timed, mut levelled) = (false, false);
    for (number, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        if all.cell_count() >= MAX_CELLS || all.text_len() >= MAX_TEXT {
            all.whole = false;
            break;
        }
        let line = parse(line);
        let level = Level::of(line.level()).or(status(line.level()));
        if !line.is_bare() {
            under = level.unwrap_or(Level::Fine);
        }
        timed |= !line.time.is_empty();
        levelled |= !line.level().is_empty();
        let number = (before + number + 1) as u32;
        let push = |table: &mut Table| {
            table.push(line.time, CellKind::Text);
            table.push(line.level(), level.map_or(CellKind::Text, Level::cell));
            table.push(&line.message, CellKind::Text);
            table.end_row();
            table.numbers.push(number);
        };
        push(&mut all);
        match under {
            Level::Error => push(&mut errors),
            Level::Warning => push(&mut warnings),
            Level::Fine => {}
        }
    }
    let keep: Vec<usize> = [(0, timed), (1, levelled), (2, true)]
        .into_iter()
        .filter_map(|(column, has)| has.then_some(column))
        .collect();
    let some = |table: Table| (table.row_count() > 0).then(|| only(table, &keep));
    Some(Log {
        all: only(all, &keep),
        errors: some(errors),
        warnings: some(warnings),
    })
}

/// `text`, the last lines of a log of `total` after its first `before`: as
/// [`read`] has it, and of one that says neither when nor how bad, a line a
/// row — it is too long to be shown as its text.
pub fn read_end(text: &str, before: usize, total: usize) -> Log {
    let mut log = read(text, before).unwrap_or_else(|| {
        let mut all = Table::of_columns("All", &["Message"]);
        for (number, line) in text.lines().enumerate() {
            if all.cell_count() >= MAX_CELLS || all.text_len() >= MAX_TEXT {
                break;
            }
            all.push(&without_colours(line), CellKind::Text);
            all.end_row();
            all.numbers.push((before + number + 1) as u32);
        }
        Log {
            all,
            errors: None,
            warnings: None,
        }
    });
    if before > 0 {
        (log.all.whole, log.all.total) = (false, Some(total as u64));
    }
    log
}

/// `table` with no more than the columns `keep`.
fn only(table: Table, keep: &[usize]) -> Table {
    if keep.len() == table.columns.len() {
        return table;
    }
    let mut out = Table::named(table.name.clone());
    out.columns = keep.iter().map(|&c| table.columns[c].clone()).collect();
    for row in 0..table.row_count() {
        for &column in keep {
            let Cell { text, kind } = table.cell(row, column);
            out.push(text, kind);
        }
        out.end_row();
    }
    out.numbers = table.numbers.clone();
    (out.whole, out.total) = (table.whole, table.total);
    out
}

/// How bad an answer of a web server is, by its number.
fn status(said: &str) -> Option<Level> {
    if said.len() != 3 || !said.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    match said.as_bytes()[0] {
        b'5' => Some(Level::Error),
        b'4' => Some(Level::Warning),
        _ => Some(Level::Fine),
    }
}

/// The colours a program writes to a terminal, left in its log.
fn without_colours(line: &str) -> std::borrow::Cow<'_, str> {
    if !line.contains('\x1b') {
        return line.into();
    }
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(at) = rest.find('\x1b') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        if let Some(code) = rest.strip_prefix('[') {
            let end = code.find(|c: char| c.is_ascii_alphabetic());
            rest = end.map_or("", |end| &code[end + 1..]);
        }
    }
    out.push_str(rest);
    out.into()
}

fn parse(line: &str) -> Line<'_> {
    let line = line.trim_end();
    if line.contains('\x1b') {
        // Read without its colours; what it says is then its own text.
        let plain = without_colours(line);
        let read = parse_plain(&plain);
        let find = |part: &str| line.find(part).map_or("", |at| &line[at..at + part.len()]);
        return Line {
            time: find(read.time),
            level: find(read.level),
            named: read.named,
            message: read.message,
        };
    }
    parse_plain(line)
}

fn parse_plain(line: &str) -> Line<'_> {
    let start = line.trim_start();
    if start.starts_with('{')
        && let Some(read) = of_json(start)
    {
        return read;
    }
    if let Some(read) = of_access(line).or_else(|| of_pairs(line)) {
        return read;
    }
    // A line set in goes on from the one above it.
    if start.len() != line.len() && !start.starts_with('[') {
        return Line {
            message: line.to_string(),
            ..Line::default()
        };
    }
    let mut read = Line::default();
    let mut rest = line;
    if let Some((time, after)) = leading_time(line) {
        (read.time, rest) = (time, after);
    } else if let Some((level, time, after)) = klog(line) {
        (read.level, read.time, rest) = (level, time, after);
        read.named = match level {
            "E" => Some("ERROR"),
            "W" => Some("WARN"),
            "F" => Some("FATAL"),
            _ => Some("INFO"),
        };
        read.message = rest.trim_start().to_string();
        return read;
    }
    // The level: a word of its own among the first few.
    let timed = !read.time.is_empty();
    let mut at = 0;
    let mut words = 0;
    while words < 8 && at < rest.len() {
        let after = &rest[at..];
        let from = at + (after.len() - after.trim_start_matches([' ', '\t', '|', '-']).len());
        let word = rest[from..].split([' ', '\t', '|']).next().unwrap_or("");
        if word.is_empty() {
            break;
        }
        let bare = word.trim_matches(|c: char| !c.is_ascii_alphanumeric());
        // In a sentence, "error" is a word like another: it is the level
        // set apart by its case or its marks, or first after the time.
        let set_apart = bare.len() < word.len() || bare.bytes().all(|b| b.is_ascii_uppercase());
        let first = words == 0 && timed;
        let short = logcat(bare).filter(|_| timed && words >= 2 && bare == word);
        if (set_apart || first) && Level::of(bare).is_some() || short.is_some() {
            let start = from + word.find(bare).unwrap_or(0);
            read.level = &rest[start..start + bare.len()];
            read.named = short;
            let before = rest[..from].trim_matches([' ', '\t', '|', '-', ':']);
            let after = rest[from + word.len()..].trim_start_matches([' ', '\t', '|', '-', ':']);
            read.message = match before.is_empty() {
                true => after.to_string(),
                false => format!("{before} {after}"),
            };
            return read;
        }
        // Past the first word, only what stands between marks — a thread,
        // a module — may come before it, or a process's number.
        words += 1;
        at = from + word.len();
        if !timed && words >= 2 {
            break;
        }
    }
    read.message = match timed {
        true => rest
            .trim_start_matches([' ', '\t', '|', '-', ':', ']', ','])
            .to_string(),
        false => rest.to_string(),
    };
    read
}

/// Android's one letter for how bad a line is.
fn logcat(word: &str) -> Option<&'static str> {
    Some(match word {
        "V" => "VERBOSE",
        "D" => "DEBUG",
        "I" => "INFO",
        "W" => "WARN",
        "E" => "ERROR",
        "F" => "FATAL",
        _ => return None,
    })
}

/// `E0102 10:11:12.123456   123 file.go:1] message`.
fn klog(line: &str) -> Option<(&str, &str, &str)> {
    let bytes = line.as_bytes();
    let is = matches!(bytes.first()?, b'I' | b'W' | b'E' | b'F')
        && bytes.len() > 14
        && bytes[1..5].iter().all(u8::is_ascii_digit)
        && bytes[5] == b' ';
    if !is {
        return None;
    }
    let (length, _) = clock(&line[6..])?;
    Some((&line[..1], &line[1..6 + length], &line[6 + length..]))
}

/// The time a line begins with, in brackets or not, and what is after it.
fn leading_time(line: &str) -> Option<(&str, &str)> {
    let bracket = line.starts_with(['[', '(']);
    let said = &line[usize::from(bracket)..];
    let length = date_and_clock(said)?;
    let mut rest = &said[length..];
    if bracket {
        rest = rest.trim_start_matches([']', ')']);
    }
    Some((&said[..length], rest))
}

/// How much of `text`'s start is digits, up to `most`.
fn digits(text: &str, most: usize) -> usize {
    text.bytes()
        .take(most)
        .take_while(u8::is_ascii_digit)
        .count()
}

/// `10:11:12`, its part of a second and its zone: how long it is, and
/// whether a zone was said.
fn clock(text: &str) -> Option<(usize, bool)> {
    let hours = digits(text, 2);
    let mut at = hours;
    if hours == 0 {
        return None;
    }
    for _ in 0..2 {
        if text.as_bytes().get(at) != Some(&b':') || digits(&text[at + 1..], 2) != 2 {
            return None;
        }
        at += 3;
    }
    if matches!(text.as_bytes().get(at), Some(b'.' | b',' | b':')) {
        let part = digits(&text[at + 1..], 9);
        if part > 0 {
            at += 1 + part;
        }
    }
    let rest = &text[at..];
    if rest.starts_with('Z') {
        return Some((at + 1, true));
    }
    let zone = rest.strip_prefix(' ').unwrap_or(rest);
    if zone.starts_with(['+', '-']) {
        let hours = digits(&zone[1..], 4);
        let long = match (hours, zone.as_bytes().get(3)) {
            (4, _) => Some(5),
            (2, Some(b':')) if digits(&zone[4..], 2) == 2 => Some(6),
            _ => None,
        };
        if let Some(long) = long {
            return Some((at + (rest.len() - zone.len()) + long, true));
        }
    }
    if rest.starts_with(" UTC") {
        return Some((at + 4, true));
    }
    Some((at, false))
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// How long the date and time at `text`'s start are.
fn date_and_clock(text: &str) -> Option<usize> {
    if !text.is_char_boundary(text.len().min(4)) {
        return None;
    }
    let bytes = text.as_bytes();
    let dated = |at: usize| -> Option<usize> {
        // `T`, a space or — nginx's — none between the two.
        let rest = text.get(at..)?;
        let gap = rest.len() - rest.trim_start_matches([' ', 'T', 't', ':', ',']).len();
        let (length, _) = clock(rest.get(gap..)?)?;
        (gap > 0).then_some(at + gap + length)
    };
    // 2024-01-02, 2024/01/02, 20240102
    let year = digits(text, 8);
    let sep = |at: usize| matches!(bytes.get(at), Some(b'-' | b'/' | b'.'));
    if year == 4 && sep(4) && digits(text.get(5..)?, 2) == 2 && sep(7) {
        let day = digits(text.get(8..)?, 2);
        return dated(8 + day);
    }
    if year == 8 {
        return dated(8);
    }
    // 01-02, 02/01/2024
    if year == 2 && sep(2) && digits(text.get(3..)?, 2) == 2 {
        let end = match sep(5) {
            true => 6 + digits(text.get(6..)?, 4),
            false => 5,
        };
        return dated(end);
    }
    // 10/Oct/2000:13:55:36 -0700
    if (1..=2).contains(&year) && bytes.get(year) == Some(&b'/') {
        let month = text.get(year + 1..year + 4)?;
        if MONTHS.contains(&month) && digits(text.get(year + 5..)?, 4) == 4 {
            return dated(year + 9);
        }
    }
    // Mon Jan  2 10:11:12 2024
    if DAYS.contains(&text.get(..3)?) && bytes.get(3) == Some(&b' ') {
        let length = date_and_clock(text.get(4..)?)?;
        let rest = text.get(4 + length..)?;
        let year = rest.strip_prefix(' ').is_some_and(|y| digits(y, 4) == 4);
        return Some(4 + length + if year { 5 } else { 0 });
    }
    // Jan  2 10:11:12
    if MONTHS.contains(&text.get(..3)?) {
        let rest = text.get(3..)?;
        let gap = rest.len() - rest.trim_start_matches(' ').len();
        let day = digits(rest.get(gap..)?, 2);
        return (gap > 0 && day > 0).then(|| dated(3 + gap + day)).flatten();
    }
    clock(text).map(|(length, _)| length)
}

/// A line as web servers write one: `host - - [time] "GET / HTTP/1.1" 200 12`.
fn of_access(line: &str) -> Option<Line<'_>> {
    let open = line.find(" [")?;
    let close = open + line[open..].find(']')?;
    let time = &line[open + 2..close];
    if date_and_clock(time)? != time.len() {
        return None;
    }
    let rest = line[close + 1..].trim_start();
    let request = rest.strip_prefix('"')?;
    let end = request.find("\" ")?;
    let after = &request[end + 2..];
    let status = after.split(' ').next()?;
    self::status(status)?;
    let host = line[..open].split(' ').next().unwrap_or("");
    let after = after[status.len()..].trim_start();
    Some(Line {
        time,
        level: status,
        named: None,
        message: format!("{} {host} {after}", &request[..end])
            .trim_end()
            .to_string(),
    })
}

/// A line of JSON: what it says by name.
fn of_json(line: &str) -> Option<Line<'_>> {
    let Value::Object(mut said) = serde_json::from_str::<Value>(line).ok()? else {
        return None;
    };
    let mut take = |names: &[&str]| names.iter().find_map(|name| said.remove(*name));
    let time = take(&[
        "time",
        "timestamp",
        "ts",
        "@timestamp",
        "date",
        "datetime",
        "t",
    ]);
    let level = take(&[
        "level",
        "lvl",
        "severity",
        "loglevel",
        "levelname",
        "log.level",
    ]);
    let message = take(&["msg", "message", "event", "text"]);
    let of = |value: Option<Value>| match value {
        Some(Value::String(text)) => text,
        Some(Value::Null) | None => String::new(),
        Some(value) => value.to_string(),
    };
    let (time, level, mut out) = (of(time), of(level), of(message));
    if time.is_empty() && level.is_empty() {
        return None;
    }
    for (key, value) in said {
        out.push_str(if out.is_empty() { "" } else { "  " });
        out.push_str(&format!("{key}={}", of(Some(value))));
    }
    // As the line writes them: each is in it word for word, or is a number.
    let written = |text: &str| line.find(text).map_or("", |at| &line[at..at + text.len()]);
    Some(Line {
        time: written(&time),
        level: written(&level),
        // Pino's and Bunyan's numbers.
        named: match level.as_str() {
            "10" => Some("TRACE"),
            "20" => Some("DEBUG"),
            "30" => Some("INFO"),
            "40" => Some("WARN"),
            "50" => Some("ERROR"),
            "60" => Some("FATAL"),
            _ => None,
        },
        message: out,
    })
}

/// A line of `key=value`s: `time=… level=info msg="…"`.
fn of_pairs(line: &str) -> Option<Line<'_>> {
    if !(line.contains("level=") || line.contains("lvl=") || line.contains("severity=")) {
        return None;
    }
    let mut read = Line::default();
    let mut rest = line.trim();
    let mut others = String::new();
    while !rest.is_empty() {
        let end = rest.find(['=', ' ']).unwrap_or(rest.len());
        let key = &rest[..end];
        if !rest[end..].starts_with('=') {
            others.push_str(if others.is_empty() { "" } else { "  " });
            others.push_str(key);
            rest = rest[end..].trim_start();
            continue;
        }
        let value = &rest[end + 1..];
        let (said, after) = match value.strip_prefix('"') {
            Some(quoted) => {
                let mut escaped = false;
                let close = quoted.find(|c| {
                    let closes = c == '"' && !escaped;
                    escaped = c == '\\' && !escaped;
                    closes
                });
                let close = close.unwrap_or(quoted.len());
                (
                    &quoted[..close],
                    quoted.get(close + 1..).unwrap_or_default(),
                )
            }
            None => value.split_at(value.find(' ').unwrap_or(value.len())),
        };
        match key {
            "time" | "ts" | "timestamp" | "t" if read.time.is_empty() => read.time = said,
            "level" | "lvl" | "severity" if read.level.is_empty() => read.level = said,
            "msg" | "message" if read.message.is_empty() => {
                read.message = said.replace("\\\"", "\"");
            }
            _ => {
                others.push_str(if others.is_empty() { "" } else { "  " });
                others.push_str(&rest[..rest.len() - after.len()]);
            }
        }
        rest = after.trim_start();
    }
    Level::of(read.level)?;
    if !others.is_empty() {
        let gap = if read.message.is_empty() { "" } else { "  " };
        read.message.push_str(gap);
        read.message.push_str(&others);
    }
    Some(read)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(line: &str) -> (String, String, String) {
        let read = parse(line);
        (read.time.into(), read.level().into(), read.message)
    }

    #[track_caller]
    fn is(line: &str, time: &str, level: &str, message: &str) {
        assert_eq!(
            parts(line),
            (time.to_string(), level.to_string(), message.to_string()),
            "{line}"
        );
    }

    #[test]
    fn a_log_is_told_by_its_name() {
        for name in ["a.log", "A.LOG", "a.log.1", "a.log.2024-01-02"] {
            assert!(is_log(Path::new(name)), "{name}");
        }
        for name in ["a.log.gz", "log", "changelog", "a.log.rs", "login.rs"] {
            assert!(!is_log(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn the_ways_programs_write_a_line_are_read() {
        is(
            "2024-01-02T10:11:12.123Z INFO server: listening on :80",
            "2024-01-02T10:11:12.123Z",
            "INFO",
            "server: listening on :80",
        );
        is(
            "2024-01-02 10:11:12,123 [main] ERROR com.shop.App - It broke",
            "2024-01-02 10:11:12,123",
            "ERROR",
            "[main] com.shop.App - It broke",
        );
        is(
            "[2024-01-02 10:11:12 +0000] [123] [INFO] Booting",
            "2024-01-02 10:11:12 +0000",
            "INFO",
            "[123] Booting",
        );
        is(
            "2024/01/02 10:11:12 http: panic serving",
            "2024/01/02 10:11:12",
            "",
            "http: panic serving",
        );
        is(
            "2024/01/02 10:11:12 [error] 12#12: *1 open() failed",
            "2024/01/02 10:11:12",
            "error",
            "12#12: *1 open() failed",
        );
        is(
            "Jan  2 10:11:12 host sshd[12]: Accepted",
            "Jan  2 10:11:12",
            "",
            "host sshd[12]: Accepted",
        );
        is(
            "Fri Jan  2 10:11:12 2024 - started",
            "Fri Jan  2 10:11:12 2024",
            "",
            "started",
        );
        is(
            "01-02 10:11:12.123  1234  5678 E Tag: it broke",
            "01-02 10:11:12.123",
            "ERROR",
            "1234  5678 Tag: it broke",
        );
        is(
            "W0102 10:11:12.123456   12 file.go:1] slow",
            "0102 10:11:12.123456",
            "WARN",
            "12 file.go:1] slow",
        );
        is("WARNING: no config", "", "WARNING", "no config");
        is("[ERROR] no config", "", "ERROR", "no config");
        is("10:11:12 error it broke", "10:11:12", "error", "it broke");
        is(
            "\x1b[2m2024-01-02T10:11:12Z\x1b[0m \x1b[31mERROR\x1b[0m it broke",
            "2024-01-02T10:11:12Z",
            "ERROR",
            "it broke",
        );
        is(
            "127.0.0.1 - - [10/Oct/2000:13:55:36 -0700] \"GET /a HTTP/1.1\" 404 12",
            "10/Oct/2000:13:55:36 -0700",
            "404",
            "GET /a HTTP/1.1 127.0.0.1 12",
        );
        is(
            r#"{"level":50,"time":1704190272,"msg":"it broke","pid":12}"#,
            "1704190272",
            "ERROR",
            "it broke  pid=12",
        );
        is(
            r#"time="2024-01-02T10:11:12Z" level=warning msg="disk \"a\" full" free=2%"#,
            "2024-01-02T10:11:12Z",
            "warning",
            r#"disk "a" full  free=2%"#,
        );
    }

    #[test]
    fn a_line_that_says_neither_is_its_message() {
        for line in [
            "    at com.shop.App.main(App.java:12)",
            "An error in a sentence is no level",
            "Caused by: java.io.IOException",
            "日本語のログ",
            "{\"a\": 1}",
            "10 green bottles",
            "é",
        ] {
            is(line, "", "", line);
        }
    }

    const LOG: &str = "\
2024-01-02 10:11:12 INFO one

2024-01-02 10:11:13 ERROR two
  at a
  at b
2024-01-02 10:11:14 WARN three
2024-01-02 10:11:15 INFO four
";

    #[test]
    fn errors_and_warnings_have_tables_with_their_own_lines() {
        let log = read(LOG, 100).unwrap();
        assert_eq!(log.all.numbers, [101, 103, 104, 105, 106, 107]);
        let errors = log.errors.unwrap();
        assert_eq!(errors.numbers, [103, 104, 105]);
        assert_eq!(errors.cell(0, 1).kind, CellKind::Error);
        assert_eq!(errors.cell(2, 2).text, "  at b");
        let warnings = log.warnings.unwrap();
        assert_eq!(warnings.numbers, [106]);
        assert_eq!(warnings.cell(0, 1).kind, CellKind::Warning);
    }

    #[test]
    fn what_no_line_says_has_no_column_and_prose_is_no_log() {
        let log = read("ERROR: one\nINFO: two\n", 0).unwrap();
        assert_eq!(log.all.column_count(), 2);
        assert_eq!(log.all.columns[0].name, "Level");
        assert_eq!(log.all.cell(0, 1).text, "one");
        assert!(log.warnings.is_none());
        assert!(read("Building\nDone in 3 s\n", 0).is_none());
    }
}
