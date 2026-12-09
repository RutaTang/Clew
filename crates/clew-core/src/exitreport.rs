//! What is said of a process that ended on its own and not cleanly, and the
//! reading of it.
//!
//! clew-server says it ([`report`]) in a status notice, just ahead of the
//! word that the process is gone. The app reads the process's last words
//! back out of that notice ([`last_words`]) for a language server that died:
//! what it then says of the server is the server's own complaint — "unknown
//! option", "no toolchain installed" — rather than an exit code. The notice
//! is free text on the wire, so both ends take its form from here.

/// How much of what the process wrote a report quotes.
const QUOTED_CHARS: usize = 400;
/// Between two quoted lines.
const BETWEEN: &str = " | ";
/// How a report says a process ended on a signal.
const BY_SIGNAL: &str = "was terminated by a signal";
/// How a report begins saying a process ended with an exit code.
const WITH_CODE: &str = "exited with code ";

/// How a process is named in the server's log and in its report: the
/// program's name, and the handle its client knows it by.
pub fn label(program: &str, proc: u64) -> String {
    let name = std::path::Path::new(program)
        .file_name()
        .map_or_else(|| program.to_string(), |n| n.to_string_lossy().into_owned());
    format!("{name} (process {proc})")
}

/// The one-line report of the process named by `label` ([`label`]), which
/// ended with `code` — `None`: on a signal — quoting the end of `said`, the
/// lines it wrote to stderr.
pub fn report(label: &str, code: Option<i32>, said: &[String]) -> String {
    let how = match code {
        Some(code) => format!("{WITH_CODE}{code}"),
        None => BY_SIGNAL.to_string(),
    };
    if said.is_empty() {
        return format!("{label} {how}");
    }
    // The last lines are the likeliest to say why.
    let joined = said.join(BETWEEN);
    let skip = joined.chars().count().saturating_sub(QUOTED_CHARS);
    let quoted: String = joined.chars().skip(skip).collect();
    let ellipsis = if skip > 0 { "…" } else { "" };
    format!("{label} {how}: {ellipsis}{quoted}")
}

/// What `report` quotes of process `proc`, if it is that process's report:
/// nothing, for one that wrote nothing.
fn quoted(report: &str, proc: u64) -> Option<&str> {
    let (_, how) = report.split_once(&format!("(process {proc}) "))?;
    let after = match how.strip_prefix(BY_SIGNAL) {
        Some(after) => after,
        None => how
            .strip_prefix(WITH_CODE)?
            .trim_start_matches(|c: char| c == '-' || c.is_ascii_digit()),
    };
    match after {
        "" => Some(""),
        _ => after.strip_prefix(": "),
    }
}

/// Whether `notice` is the report of process `proc`'s end.
pub fn is_of(notice: &str, proc: u64) -> bool {
    quoted(notice, proc).is_some()
}

/// The last line process `proc` wrote, read out of its `report`. `None` for
/// the report of another process, for one that quotes nothing, and for a
/// notice that is no report at all.
pub fn last_words(report: &str, proc: u64) -> Option<&str> {
    let last = quoted(report, proc)?.rsplit(BETWEEN).next()?.trim();
    (!last.is_empty()).then_some(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(said: &[&str]) -> Vec<String> {
        said.iter().map(|line| line.to_string()).collect()
    }

    /// A process is named by its program, without the folders it is in, and
    /// by its handle.
    #[test]
    fn a_process_is_named_by_its_program_and_handle() {
        assert_eq!(label("/home/me/.elan/bin/lake", 3), "lake (process 3)");
        assert_eq!(label("lake", 3), "lake (process 3)");
    }

    /// The last line a process wrote is read back out of its report, by the
    /// process it is the report of.
    #[test]
    fn a_reports_last_line_is_read_back() {
        let said = lines(&["Watchdog error: cannot read the request", "Bool expected"]);
        let line = report("lake (process 3)", Some(1), &said);
        assert_eq!(
            line,
            "lake (process 3) exited with code 1: Watchdog error: cannot read the request | Bool expected"
        );
        assert_eq!(last_words(&line, 3), Some("Bool expected"));
        // Another process's report says nothing of this one.
        assert_eq!(last_words(&line, 30), None);
        assert_eq!(last_words(&line, 4), None);
        // Ended on a signal, or with a negative code: read the same.
        let killed = report("lake (process 3)", None, &lines(&["out of memory"]));
        assert_eq!(last_words(&killed, 3), Some("out of memory"));
        let negative = report("lake (process 3)", Some(-2), &lines(&["no such file"]));
        assert_eq!(last_words(&negative, 3), Some("no such file"));
    }

    /// A process that wrote nothing has no last words, and neither has a
    /// notice about something else.
    #[test]
    fn nothing_written_is_nothing_read() {
        let silent = report("lake (process 3)", Some(1), &[]);
        assert_eq!(silent, "lake (process 3) exited with code 1");
        assert_eq!(last_words(&silent, 3), None);
        // It is that process's report all the same, and nobody else's.
        assert!(is_of(&silent, 3));
        assert!(!is_of(&silent, 4));
        assert!(!is_of("Watching 3 folders", 3));
        assert!(!is_of("lake (process 3) exited with code 1 and more", 3));
        assert_eq!(last_words("Watching 3 folders", 3), None);
        assert_eq!(last_words("(process 3) is still running: yes", 3), None);
        assert_eq!(last_words("", 3), None);
    }

    /// A report quotes the end of what was written, and says so when it
    /// leaves the beginning out; the last line is still whole.
    #[test]
    fn a_long_complaint_is_quoted_from_its_end() {
        let said = lines(&[&"x".repeat(900), "the last line"]);
        let line = report("lake (process 3)", Some(1), &said);
        assert!(
            line.starts_with("lake (process 3) exited with code 1: …x"),
            "{line}"
        );
        assert_eq!(last_words(&line, 3), Some("the last line"));
    }
}
