//! Acronyms, where a text spells them out: "Debug Adapter Protocol (DAP)",
//! "LSP (Language Server Protocol)". An all-caps name is no acronym by
//! itself: `MAX` and `SYSTEM` are constants.

/// The words that may sit inside a spelled-out acronym without a letter of
/// their own ("Bring Your Own Key", "Line of Business").
const FILLERS: &[&str] = &[
    "of", "and", "the", "for", "to", "in", "on", "a", "an", "&", "from", "with", "by",
];

/// Every acronym `text` — plain words, its spaces one each — spells out,
/// with its expansion: "Long Form (ABBR)" or "ABBR (Long Form)", where the
/// long form's initials are the acronym's capitals in order (filler words
/// aside). "The debugger (DAP)" spells nothing out; neither does "UI (it
/// goes in the status bar)".
pub fn spelled_in(text: &str) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = Vec::new();
    let mut rest = text;
    let mut before = String::new();
    while let Some(open) = rest.find('(') {
        let Some(len) = rest[open..].find(')') else {
            break;
        };
        let head = &rest[..open];
        let inner = rest[open + 1..open + len].trim();
        before.push_str(head);
        let words_before: Vec<&str> = before.split_whitespace().collect();
        // "Long Form (ABBR)" — or "(ABBR, Smith 1997)", and "Long Forms
        // (ABBRs)", of which one is meant.
        let short = inner.split([',', ';']).next().unwrap_or("").trim();
        let many = short.strip_suffix('s').filter(|one| is_acronym(one));
        let abbr = many.unwrap_or(short);
        if is_acronym(abbr)
            && let Some(long) = spelled_out(abbr, &words_before, true)
        {
            let long = match many {
                Some(_) => one_of(&long),
                None => long,
            };
            found.push((abbr.to_string(), long));
        }
        // "ABBR (Long Form)".
        if let Some(abbr) = words_before
            .last()
            .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()))
            && is_acronym(abbr)
        {
            let words: Vec<&str> = inner.split_whitespace().collect();
            if let Some(long) = spelled_out(abbr, &words, false)
                && long.split_whitespace().count() == words.len()
            {
                found.push((abbr.to_string(), long));
            }
        }
        before.push_str(&rest[open..open + len + 1]);
        rest = &rest[open + len + 1..];
    }
    found
}

/// The words of `words` that spell `abbr` out: its capitals are the initials
/// of consecutive words, fillers aside — the last words when `from_end`
/// ("Long Form (ABBR)"), the first otherwise ("ABBR (Long Form)").
fn spelled_out(abbr: &str, words: &[&str], from_end: bool) -> Option<String> {
    let letters: Vec<char> = abbr
        .chars()
        .filter(|c| c.is_ascii_uppercase())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let clean = |w: &str| {
        w.trim_matches(|c: char| !(c.is_alphanumeric() || c == '-' || c == '&'))
            .to_string()
    };
    let mut taken: Vec<String> = Vec::new();
    let mut want = letters.len();
    let ordered: Vec<&str> = if from_end {
        words.iter().rev().copied().collect()
    } else {
        words.to_vec()
    };
    for w in ordered {
        if want == 0 {
            break;
        }
        let word = clean(w);
        // A hyphenated word gives an initial per part ("Just-In-Time") — or
        // one for all of it ("Generative Pre-trained Transformer").
        let initials: Vec<char> = word
            .split('-')
            .filter_map(|p| p.chars().next())
            .map(|c| c.to_ascii_lowercase())
            .collect();
        let spells = |initials: &[char]| {
            let needed = if from_end {
                &letters[want.saturating_sub(initials.len())..want]
            } else {
                let done = letters.len() - want;
                &letters[done..(done + initials.len()).min(letters.len())]
            };
            !initials.is_empty() && initials == needed
        };
        let whole = spells(&initials).then_some(initials.len());
        let one = || (initials.len() > 1 && spells(&initials[..1])).then_some(1);
        if let Some(spelled) = whole.or_else(one) {
            want -= spelled;
            taken.push(word);
        } else if !taken.is_empty() && FILLERS.contains(&word.to_lowercase().as_str()) {
            taken.push(word);
        } else {
            return None;
        }
    }
    if want != 0 {
        return None;
    }
    if from_end {
        taken.reverse();
    }
    Some(taken.join(" "))
}

/// One of what `words` name several of: "neural networks" as "neural
/// network".
fn one_of(words: &str) -> String {
    let (stem, end) = if let Some(stem) = words.strip_suffix("ies") {
        (stem, "y")
    } else if ["sses", "xes", "ches", "shes"]
        .iter()
        .any(|of| words.ends_with(of))
    {
        (&words[..words.len() - 2], "")
    } else if words.ends_with("ss") {
        (words, "")
    } else {
        (words.strip_suffix('s').unwrap_or(words), "")
    };
    format!("{stem}{end}")
}

/// Whether `name` is shaped like an acronym: two to eight characters, all
/// upper case letters or digits, at least two letters (`LSP`, `DAP`,
/// `HTTP2`; not `A`, `V2`, `MAX_LEN`). The shape alone makes no term: it is
/// only an acronym where a text spells it out ([`spelled_in`]).
pub fn is_acronym(name: &str) -> bool {
    let n = name.chars().count();
    (2..=8).contains(&n)
        && name
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        && name.chars().filter(char::is_ascii_uppercase).count() >= 2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acronyms_are_where_a_text_spells_them_out() {
        let found = |text: &str| -> Vec<String> {
            let found = spelled_in(text).into_iter();
            found
                .map(|(abbr, long)| format!("{abbr}: {long}"))
                .collect()
        };
        assert_eq!(
            found("Talks the Debug Adapter Protocol (DAP) to the adapter."),
            ["DAP: Debug Adapter Protocol"]
        );
        assert_eq!(
            found("Asks the LSP (Language Server Protocol) server."),
            ["LSP: Language Server Protocol"]
        );
        assert_eq!(
            found("Bring Your Own Key (BYOK), and a Line of Business (LOB) report"),
            ["BYOK: Bring Your Own Key", "LOB: Line of Business"]
        );
        assert_eq!(found("Compiled Just-In-Time (JIT)."), ["JIT: Just-In-Time"]);
        // As papers write them: several at once, a citation beside it, and
        // a word whose parts spell one letter.
        assert_eq!(
            found("We use convolutional neural networks (CNNs) here."),
            ["CNN: convolutional neural network"]
        );
        assert_eq!(
            found(
                "a long short-term memory (LSTM, Hochreiter 1997) and support vector classes (SVCs)"
            ),
            ["LSTM: long short-term memory", "SVC: support vector class"]
        );
        assert_eq!(
            found("the Generative Pre-trained Transformer (GPT)"),
            ["GPT: Generative Pre-trained Transformer"]
        );
        assert_eq!(
            found("BERT (Bidirectional Encoder Representations from Transformers)"),
            ["BERT: Bidirectional Encoder Representations from Transformers"]
        );
        for nothing in [
            "The debugger (DAP) runs.",
            "UI (it goes in the status bar)",
            "Counts (2) of them",
            "A constant, SYSTEM.",
            "(",
            "",
        ] {
            assert_eq!(found(nothing), [""; 0], "{nothing:?}");
        }
    }

    #[test]
    fn acronyms_are_short_all_caps_names() {
        for yes in ["LSP", "DAP", "HTTP2", "IO", "UUID"] {
            assert!(is_acronym(yes), "{yes}");
        }
        for no in ["A", "V2", "MAX_LEN", "Lsp", "TOOLONGNAME", "42"] {
            assert!(!is_acronym(no), "{no}");
        }
    }
}
