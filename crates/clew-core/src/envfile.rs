//! `.env` files: the names a program is started with, and what each is set
//! to — as a table, its secrets told from the rest, so that a screen
//! shared or looked over shows none of them.

use std::path::Path;

use crate::tables::{CellKind, Table, kind_of};

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// Whether `path` names a file of variables a program is started with.
pub fn is_env(path: &Path) -> bool {
    let name = file_name(path);
    name == ".env"
        || name.starts_with(".env.")
        || name.ends_with(".env")
        || matches!(
            name.as_str(),
            ".flaskenv" | ".dev.vars" | "env.example" | "env.sample"
        )
}

/// Whether what it is set to is there to be copied and filled in, and no
/// secret: `.env.example`.
fn is_example(path: &Path) -> bool {
    let name = file_name(path);
    [
        "example", "sample", "template", "dist", "defaults", "schema",
    ]
    .iter()
    .any(|word| name.contains(word))
}

/// The variables of a file.
#[derive(Debug, Clone)]
pub struct Env {
    /// Name, value and — where the file says something of any — comment.
    pub table: Table,
    /// The line each is set on, from 0.
    pub lines: Vec<u32>,
    /// Whether each one's value is to be shown only when asked for.
    pub secret: Vec<bool>,
}

/// The column of [`Env::table`] its values are in.
pub const VALUES: usize = 1;

/// `text`, the file `path`'s, as its variables: `None` where it sets none.
pub fn read(path: &Path, text: &str) -> Option<Env> {
    struct Variable {
        name: String,
        value: String,
        comment: String,
        line: u32,
    }
    let mut found: Vec<Variable> = Vec::new();
    // The comment lines right over the next variable.
    let mut over: Vec<&str> = Vec::new();
    let mut lines = text.lines().enumerate();
    while let Some((number, line)) = lines.next() {
        let line = line.trim_start_matches('\u{feff}').trim();
        if line.is_empty() {
            over.clear();
            continue;
        }
        if let Some(comment) = line.strip_prefix('#') {
            let comment = comment.trim_start_matches('#').trim();
            // A rule drawn between two parts of the file is no comment.
            match comment.chars().any(char::is_alphanumeric) {
                true => over.push(comment),
                false => over.clear(),
            }
            continue;
        }
        let set = line.strip_prefix("export ").unwrap_or(line);
        let Some((name, rest)) = set.split_once('=') else {
            over.clear();
            continue;
        };
        let name = name.trim();
        if name.is_empty() || name.contains(char::is_whitespace) {
            over.clear();
            continue;
        }
        let rest = rest.trim_start();
        let quote = rest.chars().next().filter(|c| "\"'`".contains(*c));
        let (value, beside) = match quote {
            Some(quote) => {
                // To the quote that closes it, over as many lines as that
                // takes; with none, the line as it is.
                let mut whole = rest[1..].to_string();
                let mut ahead = lines.clone();
                let mut end = closing(&whole, quote);
                while end.is_none() {
                    let Some((_, next)) = ahead.next() else { break };
                    let from = whole.len();
                    whole.push('\n');
                    whole.push_str(next);
                    end = closing(&whole[from..], quote).map(|at| at + from);
                }
                match end {
                    Some(end) => {
                        if whole[..end].contains('\n') {
                            lines = ahead;
                        }
                        let beside = whole[end + 1..].trim().to_string();
                        whole.truncate(end);
                        if quote == '"' {
                            whole = whole.replace("\\n", "\n").replace("\\\"", "\"");
                        }
                        (whole, beside)
                    }
                    None => (rest.to_string(), String::new()),
                }
            }
            None => match rest.starts_with('#') {
                true => (String::new(), rest.to_string()),
                false => match rest.find(" #") {
                    Some(at) => (rest[..at].trim_end().into(), rest[at..].trim().into()),
                    None => (rest.to_string(), String::new()),
                },
            },
        };
        let beside = beside.trim_start_matches('#').trim();
        let comment = match beside.is_empty() {
            true => over.join(" "),
            false => beside.to_string(),
        };
        over.clear();
        found.push(Variable {
            name: name.to_string(),
            value,
            comment,
            line: number as u32,
        });
    }
    if found.is_empty() {
        return None;
    }
    let example = is_example(path);
    let said = found.iter().any(|variable| !variable.comment.is_empty());
    let columns = ["Name", "Value", "Comment"];
    let mut table = Table::of_columns("", &columns[..if said { 3 } else { 2 }]);
    let mut lines = Vec::with_capacity(found.len());
    let mut secret = Vec::with_capacity(found.len());
    for variable in &found {
        table.push(&variable.name, CellKind::Text);
        // Text all of them: a port is no amount.
        table.push(&variable.value, CellKind::Text);
        if said {
            table.push(&variable.comment, CellKind::Text);
        }
        table.end_row();
        lines.push(variable.line);
        secret.push(!example && !is_plain(&variable.value));
    }
    Some(Env {
        table,
        lines,
        secret,
    })
}

/// Where `quote` closes `text`, not under a backslash.
fn closing(text: &str, quote: char) -> Option<usize> {
    let mut escaped = false;
    for (at, c) in text.char_indices() {
        match c {
            '\\' if quote == '"' => escaped = !escaped,
            c if c == quote && !escaped => return Some(at),
            _ => escaped = false,
        }
    }
    None
}

/// Whether a value is none to hide, whatever it is of: nothing, yes or no,
/// a port, the few words programs are told how to run by.
fn is_plain(value: &str) -> bool {
    const WORDS: [&str; 22] = [
        "true",
        "false",
        "yes",
        "no",
        "on",
        "off",
        "development",
        "dev",
        "production",
        "prod",
        "staging",
        "test",
        "local",
        "localhost",
        "trace",
        "debug",
        "info",
        "warn",
        "warning",
        "error",
        "utf-8",
        "utc",
    ];
    value.is_empty()
        || is_here(value)
        || WORDS.iter().any(|word| value.eq_ignore_ascii_case(word))
        || (value.len() <= 5 && kind_of(value) == CellKind::Number)
}

/// Whether a value is an address on this computer with no one's name in it,
/// nor anything after its path: `http://localhost:3000`.
fn is_here(value: &str) -> bool {
    let Some((_, rest)) = value.split_once("://") else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or_default();
    let name = host.rsplit_once(':').map_or(host, |(name, _)| name);
    ["localhost", "127.0.0.1", "0.0.0.0", "[::1]"].contains(&name)
        && !value.contains(['@', '?', '#', '=', ' '])
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_address_on_this_computer_is_no_secret() {
        for plain in ["http://localhost:3000", "redis://127.0.0.1:6379/0"] {
            assert!(is_plain(plain), "{plain}");
        }
        for secret in [
            "postgres://u:p@localhost/db",
            "https://hooks.example.com/T0/B0/x",
            "http://localhost:3000?token=a",
            "http://localhost.example.com",
        ] {
            assert!(!is_plain(secret), "{secret}");
        }
    }

    use super::*;

    fn rows(env: &Env) -> Vec<Vec<String>> {
        (0..env.table.row_count())
            .map(|row| {
                (0..env.table.row_len(row))
                    .map(|column| env.table.cell(row, column).text.to_string())
                    .collect()
            })
            .collect()
    }

    #[test]
    fn a_file_of_variables_is_told_by_its_name() {
        for name in [
            ".env",
            ".env.local",
            "prod.env",
            ".env.example",
            "a/.flaskenv",
        ] {
            assert!(is_env(Path::new(name)), "{name}");
        }
        for name in ["env.rs", ".envrc", "environment.txt", "env"] {
            assert!(!is_env(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn each_variable_is_a_row_with_what_is_said_of_it() {
        let text = "\
# ---- Server ----

# Where it listens
PORT=3000
export HOST = localhost
DATABASE_URL=\"postgres://me:pw@db/app\"  # the main one
KEY='-----BEGIN-----
abc
-----END-----'
EMPTY=
NOTE=a#b
COLOR=red # or blue
not a variable
";
        let env = read(Path::new(".env"), text).unwrap();
        assert_eq!(
            rows(&env),
            [
                ["PORT", "3000", "Where it listens"],
                ["HOST", "localhost", ""],
                ["DATABASE_URL", "postgres://me:pw@db/app", "the main one"],
                ["KEY", "-----BEGIN-----\nabc\n-----END-----", ""],
                ["EMPTY", "", ""],
                ["NOTE", "a#b", ""],
                ["COLOR", "red", "or blue"],
            ]
        );
        assert_eq!(env.lines, [3, 4, 5, 6, 9, 10, 11]);
        assert_eq!(env.secret, [false, false, true, true, false, true, true]);
    }

    #[test]
    fn an_example_hides_nothing_and_a_quote_left_open_ends_with_its_line() {
        let env = read(Path::new(".env.example"), "KEY=\"changeme\nB=1\n").unwrap();
        assert_eq!(rows(&env), [["KEY", "\"changeme"], ["B", "1"]]);
        assert_eq!(env.secret, [false, false]);
        assert!(read(Path::new(".env"), "# nothing here\n\n").is_none());
    }
}
