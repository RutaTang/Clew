//! What was said, read as one of the window's commands when it plainly is
//! one ("open the call graph", "hide the minimap", "dark mode") — and as
//! nothing when it is more than that ("explain the call graph"), so the
//! words go to the agent instead.
//!
//! A title is matched by its words, in any order, the way people say it:
//! verbs that only mean "do it" (open, go to, toggle) count for nothing on
//! either side; a title's category (`View:`, `Sidebar:`) and its
//! parenthetical may be said or left out; and "show" and "hide" must agree
//! with the title, so "close the call graph" never opens it. Every word the
//! speaker said must belong to the title — an extra word means a request,
//! not a command — and when two titles fit equally well, neither is run.

use std::cmp::Reverse;

/// Words that only say "do it", on either side.
const VERBS: &[&str] = &[
    "go",
    "to",
    "run",
    "toggle",
    "view",
    "switch",
    "bring",
    "up",
    "launch",
    "start",
    "add",
    "set",
    "put",
    "use",
    "turn",
    "change",
    "do",
    "execute",
    "jump",
    "navigate",
    "take",
    "me",
    "i",
    "want",
    "would",
    "like",
    "can",
    "could",
    "you",
    "please",
    "hey",
    "ok",
    "okay",
    "clew",
    "clue",
    "now",
    "just",
    "lets",
    "the",
    "a",
    "an",
    "my",
    "this",
    "that",
    "into",
    "for",
    // The app itself, which every command is of ("change the app's
    // language"), and pressing what is named.
    "app",
    "apps",
    "application",
    "applications",
    "clews",
    "click",
    "press",
    "tap",
];

/// Of [`VERBS`], the small words that only link the others.
const LINKING: &[&str] = &[
    "to", "the", "a", "an", "my", "this", "that", "into", "for", "me", "i", "up",
];

/// Words that ask for something to be shown.
const SHOW: &[&str] = &["show", "open", "display", "reveal", "enable", "on"];
/// Words that ask for something to be put away.
const HIDE: &[&str] = &["hide", "close", "disable", "off", "dismiss"];

/// Words said for another, as the titles spell it.
const SYNONYMS: &[(&str, &str)] = &[
    ("mode", "theme"),
    ("preferences", "settings"),
    ("prefs", "settings"),
    ("options", "settings"),
];

/// Which way a title or an utterance turns something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Polarity {
    Show,
    Hide,
    Neither,
}

/// A title, read for matching.
#[derive(Debug)]
struct Title {
    /// Words that must be said.
    required: Vec<String>,
    /// Words that may be said: its category, its parenthetical.
    optional: Vec<String>,
    polarity: Polarity,
    /// Whether what must be said is its category: the rest of it only says
    /// what it does ("Ask: Hide").
    by_category: bool,
}

/// How well what was said fits a title, better the greater: its words said
/// exactly, its optional words said, its optional words left unsaid (fewer
/// is better), its own "do it" words said, its length (shorter is better),
/// and whether its words were said in its order ("JSON to YAML" is not
/// "YAML to JSON").
type Score = (usize, usize, Reverse<usize>, usize, Reverse<usize>, bool);

/// The index in `titles` of the command `utterance` names, if it plainly
/// names exactly one.
pub fn command(utterance: &str, titles: &[&str]) -> Option<usize> {
    match command_ties(utterance, titles)[..] {
        [one] => Some(one),
        _ => None,
    }
}

/// The indices in `titles` of the commands `utterance` names best, all as
/// well as each other: one when it plainly names one, none when it names
/// none.
pub fn command_ties(utterance: &str, titles: &[&str]) -> Vec<usize> {
    best_of(titles.iter().map(|title| score(utterance, title)))
}

/// The indices of the greatest of `ranks`, all as great as each other;
/// none when there is none.
fn best_of<R: Ord>(ranks: impl Iterator<Item = Option<R>>) -> Vec<usize> {
    let mut best: Option<R> = None;
    let mut tied: Vec<usize> = Vec::new();
    for (index, rank) in ranks.enumerate() {
        let Some(rank) = rank else {
            continue;
        };
        match &best {
            Some(top) if rank < *top => {}
            Some(top) if rank == *top => tied.push(index),
            _ => {
                best = Some(rank);
                tied = vec![index];
            }
        }
    }
    tied
}

/// How well `utterance` names the command titled `text`; `None` when it
/// does not.
fn score(utterance: &str, text: &str) -> Option<Score> {
    let (said, polarity) = utterance_words(utterance);
    let title = read_title(text);
    if let Some(whole) = said_whole(utterance, text, &said, &title) {
        return Some(whole);
    }
    let (exact, optional) = fits_read(&said, polarity, &title)?;
    // Equally well said, the title that says no more than was said wins:
    // "view docs" is "View Docs", not "Sidebar: Docs"; "ask" is "Ask",
    // not "Add to Ask".
    let own = words(text);
    // Its own verbs, not the small words between them, said (every word
    // said counts here, the ones that only say "do it" too): "go to ask"
    // is Ask, "add to ask" Add to Ask.
    let all_said = words(utterance);
    let verbs_said = own
        .iter()
        .filter(|w| {
            VERBS.contains(&w.as_str()) && !LINKING.contains(&w.as_str()) && all_said.contains(w)
        })
        .count();
    Some((
        exact,
        optional,
        Reverse(title.optional.len() - optional),
        verbs_said,
        Reverse(own.len()),
        in_order_of(&all_said, &own),
    ))
}

/// How well `utterance` names a title that is nothing but words that say
/// "do it" — Run — which no word said can find a place in ([`fits_read`]):
/// it is named when its own words are said and nothing else is but more
/// such words ("run", "please run now"). "Run the tests" and "run it" say
/// more, and are not it; "start" does not say it. `None` for a title that
/// has a word of its own, or one not said so.
fn said_whole(utterance: &str, text: &str, said: &[String], title: &Title) -> Option<Score> {
    let own = words(text);
    if !said.is_empty() || !title.required.is_empty() || !title.optional.is_empty() {
        return None;
    }
    let all_said = words(utterance);
    let named = !own.is_empty()
        && own.iter().all(|w| all_said.contains(w))
        && all_said.iter().all(|w| VERBS.contains(&w.as_str()));
    named.then(|| {
        (
            own.len(),
            0,
            Reverse(0),
            own.len(),
            Reverse(own.len()),
            in_order_of(&all_said, &own),
        )
    })
}

/// Whether the words of `said` that are `own`'s — as spelled, or close to
/// it — were said in `own`'s order.
fn in_order_of(said: &[String], own: &[String]) -> bool {
    let is = |w: &str, o: &str| w == o || near(w, o);
    let mut from = 0;
    for w in said.iter().filter(|w| own.iter().any(|o| is(w, o))) {
        match own[from..].iter().position(|o| is(w, o)) {
            Some(i) => from += i + 1,
            None => return false,
        }
    }
    true
}

/// How well what was said names one of the commands named alike: how well
/// its name was said; then how many of the words in its brackets that say
/// what it is were said, each as spelled ("todos" is not `todo`'s);
/// whether all of them were; how many of those that only say "do it" or
/// which way to turn something ("view", "close") — counted only when all
/// the rest were said, as a word like "a" or "close" said without the rest
/// is the speaker's, not the id's; and whether its words were said in
/// their order (`acme-wc`, not `wc-acme`).
type AlikeRank = (Score, usize, bool, usize, bool);

/// The indices in `commands` — commands named alike: each the name and,
/// for some, words of their own in brackets after it (a plugin's id) —
/// of those `utterance` names best, all as well as each other; none when
/// it names none.
///
/// What was said is read as the name alone, and as the words in a
/// command's brackets with the name: the better reading counts. So "call
/// graph" is Clew's own "Call Graph", and "call graph call graph" the
/// plugin `call-graph`'s; "word count count words" is no more the plugin
/// `word-count`'s "Word count: Count words" than another's; "… todo" is
/// `todo`'s, "… todo view" `todo-view`'s, and "… todo close" `todo-close`'s,
/// though "close" said with a command's name alone would close it.
pub fn alike_ties(utterance: &str, commands: &[(&str, Option<&str>)]) -> Vec<usize> {
    best_of(
        commands
            .iter()
            .map(|(name, aside)| alike_rank(utterance, name, *aside)),
    )
}

/// How well `utterance` names the command `name` with `aside` in brackets
/// after it ([`alike_ties`]).
fn alike_rank(utterance: &str, name: &str, aside: Option<&str>) -> Option<AlikeRank> {
    let aside = aside.map(words).unwrap_or_default();
    let none = aside.is_empty();
    let bare = score(utterance, name).map(|s| (s, 0, none, 0, none));
    if none {
        return bare;
    }
    let said = words(utterance);
    let own = words(name);
    // The name's own words that only say "do it" or which way to turn
    // something, said: the name's, never the id's ("show" said of "Lint:
    // Show warnings" is not the plugin `acme-show`'s).
    let mut names = vec![false; said.len()];
    for w in own.iter().filter(|w| only_does(w)) {
        if let Some(i) = (0..said.len()).find(|&i| !names[i] && said[i] == *w) {
            names[i] = true;
        }
    }
    let telling = aside.iter().filter(|w| !only_does(w)).count();
    // Read with every word of the id placed where it can be, and with the
    // id's words the name has too left to the name: "hide ask tools" is
    // the plugin `ask-tools`'s "Ask: Hide", its "ask" the name's.
    let read = |leave_the_names: bool| -> Option<AlikeRank> {
        let placing = |w: &str| !(leave_the_names && !only_does(w) && own.iter().any(|o| o == w));
        let (at, used) = place_id(&said, &names, &aside, |w| placing(w) && !only_does(w));
        let told = at.iter().flatten().count();
        // Its words that only say "do it" or which way to turn something
        // count only with all the rest: all of it placed again, at once.
        let every = (told == telling)
            .then(|| place_id(&said, &names, &aside, placing))
            .filter(|(every, _)| every.iter().all(Option::is_some));
        let (at, used, all, did) = match every {
            Some((every, used)) => (every, used, true, aside.len() - telling),
            None => (at, used, false, 0),
        };
        let placed: Vec<usize> = at.iter().flatten().copied().collect();
        let in_order = all && placed.windows(2).all(|pair| pair[0] < pair[1]);
        let rest: Vec<&str> = said
            .iter()
            .zip(used.iter().zip(&names))
            .filter(|(_, (used, name))| !**used || **name)
            .map(|(w, _)| w.as_str())
            .collect();
        score(&rest.join(" "), name).map(|s| (s, told, all, did, in_order))
    };
    bare.max(read(false)).max(read(true))
}

/// Where each word of `aside` that `placing` takes was said, as spelled,
/// among the words `names` leaves free (where its first word was, of two
/// run together). Placed from its last word back, each before the next
/// where it can be, so an id's words said after the name's, the name's
/// own among them, are found there: `acme-count` in "word count count
/// words acme count", not the name's first "count". With the words said
/// placed.
fn place_id(
    said: &[String],
    names: &[bool],
    aside: &[String],
    placing: impl Fn(&str) -> bool,
) -> (Vec<Option<usize>>, Vec<bool>) {
    let mut used = names.to_vec();
    let mut at = vec![None; aside.len()];
    let mut before = said.len();
    for (k, w) in aside.iter().enumerate().rev() {
        if !placing(w) {
            continue;
        }
        let place = place_spelled(said, &used, w, before)
            .or_else(|| place_spelled(said, &used, w, said.len()));
        if let Some((i, n)) = place {
            used[i..i + n].iter_mut().for_each(|u| *u = true);
            before = before.min(i);
            at[k] = Some(i);
        }
    }
    (at, used)
}

/// The last place before `before` where `word` was said as spelled among
/// the words not yet placed — as one word, or as two run together ("acme
/// 2" for `acme2`): its first word and how many. Never a word only close
/// to it: "notes" is not `notes2`.
fn place_spelled(
    said: &[String],
    used: &[bool],
    word: &str,
    before: usize,
) -> Option<(usize, usize)> {
    let before = before.min(said.len());
    if let Some(i) = (0..before).rev().find(|&i| !used[i] && said[i] == word) {
        return Some((i, 1));
    }
    (0..before.saturating_sub(1))
        .rev()
        .find(|&i| !used[i] && !used[i + 1] && format!("{}{}", said[i], said[i + 1]) == word)
        .map(|i| (i, 2))
}

/// A text as the voice reads it: its words, lowercase, one space apart —
/// so names read alike are keyed alike ("Call-Graph", "call graph…").
pub fn plain_words(text: &str) -> String {
    words(text).join(" ")
}

/// Whether `word` only says "do it", or which way to turn something.
fn only_does(word: &str) -> bool {
    VERBS.contains(&word) || SHOW.contains(&word) || HIDE.contains(&word)
}

/// [`fit`], when the way the words turn things agrees with the title's.
fn fits_read(said: &[String], polarity: Polarity, title: &Title) -> Option<(usize, usize)> {
    if said.is_empty() || title.required.is_empty() {
        return None;
    }
    let agrees = match (title.polarity, polarity) {
        (Polarity::Show, Polarity::Hide) | (Polarity::Hide, Polarity::Show) => false,
        // "Close the call graph" does not open it.
        (Polarity::Neither, Polarity::Hide) => false,
        // A title that is only its category and what it does ("Find:
        // Close"): what it does is said, or "find" would close it.
        (Polarity::Show | Polarity::Hide, said) if title.by_category => said == title.polarity,
        _ => true,
    };
    if !agrees {
        return None;
    }
    fit(said, title)
}

/// Lowercase words, apostrophes dropped (`let's` → `lets`).
fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace(['\'', '’'], "")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// The words of what was said that must find a place in a title, and which
/// way it asks to turn things.
fn utterance_words(utterance: &str) -> (Vec<String>, Polarity) {
    let mut polarity = Polarity::Neither;
    let mut out = Vec::new();
    for w in words(utterance) {
        let w = SYNONYMS
            .iter()
            .find(|(said, _)| *said == w)
            .map_or(w, |(_, meant)| meant.to_string());
        if SHOW.contains(&w.as_str()) {
            polarity = Polarity::Show;
        } else if HIDE.contains(&w.as_str()) {
            polarity = Polarity::Hide;
        } else if !VERBS.contains(&w.as_str()) {
            out.push(w);
        }
    }
    (out, polarity)
}

fn read_title(title: &str) -> Title {
    let title = title.trim_end_matches(['…', '.', '?', '!']);
    let (category, rest) = match title.split_once(':') {
        Some((category, rest)) => (category, rest),
        None => ("", title),
    };
    let (main, aside) = match rest.split_once('(') {
        Some((main, aside)) => (main, aside.trim_end_matches(')')),
        None => (rest, ""),
    };
    let mut polarity = Polarity::Neither;
    let mut required = Vec::new();
    // A title's "of" may go unsaid, or be heard as another small word
    // ("go to the top on the file"); said where a title has none, it is a
    // word of a request ("explain all of this").
    let mut main_optional = Vec::new();
    for w in words(main) {
        if w == "show" {
            polarity = Polarity::Show;
        } else if HIDE.contains(&w.as_str()) {
            polarity = Polarity::Hide;
        } else if w == "of" {
            main_optional.push(w);
        } else if !VERBS.contains(&w.as_str()) && !SHOW.contains(&w.as_str()) {
            required.push(w);
        }
    }
    let category: Vec<String> = words(category)
        .into_iter()
        .filter(|w| !VERBS.contains(&w.as_str()))
        .collect();
    let aside: Vec<String> = words(aside)
        .into_iter()
        .filter(|w| !VERBS.contains(&w.as_str()))
        .collect();
    // Nothing but a verb after the category ("Ask: Hide", "Find: Close"):
    // the category is what is named, and must be said.
    let by_category = required.is_empty();
    let optional = if by_category {
        required = category;
        main_optional.into_iter().chain(aside).collect()
    } else {
        category
            .into_iter()
            .chain(main_optional)
            .chain(aside)
            .collect()
    };
    Title {
        required,
        optional,
        polarity,
        by_category,
    }
}

/// How well the words said fit `title`: `(exact, optional)` — how many of
/// its words were said exactly as spelled, and how many of its optional
/// ones were said — or `None` if one of its words was not said, or a word
/// was said that is not its.
fn fit(said: &[String], title: &Title) -> Option<(usize, usize)> {
    let mut used = vec![false; said.len()];
    let mut exact = 0;
    for w in &title.required {
        if place(said, &mut used, w)? {
            exact += 1;
        }
    }
    let mut optional = 0;
    for w in &title.optional {
        if place(said, &mut used, w).is_some() {
            optional += 1;
        }
    }
    used.iter().all(|u| *u).then_some((exact, optional))
}

/// Find `word` among the words said not yet placed — as spelled, then
/// close to it, then as two words run together ("mini map") — and mark it
/// placed. `Some(true)` when it was said exactly.
fn place(said: &[String], used: &mut [bool], word: &str) -> Option<bool> {
    if let Some(i) = (0..said.len()).find(|i| !used[*i] && said[*i] == word) {
        used[i] = true;
        return Some(true);
    }
    if let Some(i) = (0..said.len()).find(|i| !used[*i] && near(&said[*i], word)) {
        used[i] = true;
        return Some(false);
    }
    let pair = (0..said.len().saturating_sub(1)).find(|i| {
        !used[*i] && !used[i + 1] && {
            let joined = format!("{}{}", said[*i], said[i + 1]);
            joined == word || near(&joined, word)
        }
    })?;
    used[pair] = true;
    used[pair + 1] = true;
    Some(format!("{}{}", said[pair], said[pair + 1]) == word)
}

/// Whether `a` is `b` as a speech model might spell it: one plural from
/// the other, or one letter off in a long word.
fn near(a: &str, b: &str) -> bool {
    if inflected(a, b) || inflected(b, a) {
        return true;
    }
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    a.len() >= 5 && b.len() >= 5 && edits_at_most_one(&a, &b)
}

/// Whether `x` is `y` inflected: a plural (`files`, `hierarchies`), or a
/// verb's `-ing` or `-ed` (`debugging`, `zoomed`).
fn inflected(x: &str, y: &str) -> bool {
    // A letter doubled before the ending ("running"): the word without
    // one of them, cut by its letter, not its bytes ("ññing").
    let doubled = |stem: &str| {
        let mut chars = stem.chars().rev();
        match (chars.next(), chars.next()) {
            (Some(a), Some(b)) if a == b => stem.strip_suffix(a) == Some(y),
            _ => false,
        }
    };
    x.strip_suffix("es") == Some(y)
        || x.strip_suffix('s') == Some(y)
        || x.strip_suffix("ies")
            .is_some_and(|stem| y.strip_suffix('y') == Some(stem))
        || ["ing", "ed"].iter().any(|suffix| {
            x.strip_suffix(suffix)
                .is_some_and(|stem| stem == y || doubled(stem))
        })
}

fn edits_at_most_one(a: &[char], b: &[char]) -> bool {
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    if long.len() - short.len() > 1 {
        return false;
    }
    let Some(i) = short.iter().zip(long).position(|(x, y)| x != y) else {
        return true;
    };
    if short.len() == long.len() {
        short[i + 1..] == long[i + 1..]
    } else {
        short[i..] == long[i + 1..]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Commands named alike are told apart by the words in their brackets,
    /// read with the name or not, whichever reads better — never by a
    /// word the name has too, or that only says "do it", alone.
    #[test]
    fn commands_named_alike_are_told_apart_by_the_words_in_their_brackets() {
        const NAME: &str = "Word count: Count words";
        let ties = |said: &str, asides: &[Option<&str>]| {
            let commands: Vec<(&str, Option<&str>)> = asides.iter().map(|a| (NAME, *a)).collect();
            alike_ties(said, &commands)
        };
        let both = [Some("word-count"), Some("acme-wc")];
        // The name said: its words are the name's, not an id's.
        assert_eq!(ties("word count count words", &both), [0, 1]);
        assert_eq!(ties("count words word count", &both), [0, 1]);
        assert_eq!(ties("count words", &both), [0, 1]);
        // The name and an id, or the id's own word.
        assert_eq!(ties("word count count words word count", &both), [0]);
        assert_eq!(ties("word count count words acme wc", &both), [1]);
        assert_eq!(ties("count words acme", &both), [1]);
        assert!(ties("make coffee", &both).is_empty());
        assert!(ties("word count count words too", &both).is_empty());
        // Clew's own beside them: the name said is its.
        let with_own = [None, Some("word-count"), Some("acme-wc")];
        assert_eq!(ties("word count count words", &with_own), [0]);
        assert_eq!(ties("count words word count", &with_own), [0]);
        assert_eq!(ties("word count count words word count", &with_own), [1]);
        // A word both ids have names neither; one id inside another, the
        // one said whole.
        let ids = [Some("acme-wc"), Some("beta-wc")];
        assert_eq!(ties("word count count words wc", &ids), [0, 1]);
        let ids = [Some("acme-wc"), Some("wc")];
        assert_eq!(ties("word count count words wc", &ids), [1]);
        assert_eq!(ties("count words wc", &ids), [1]);
        assert_eq!(ties("word count count words acme", &ids), [0]);
        // Words that only say "do it", or which way to turn something:
        // they tell ids apart said with the rest of one, never alone.
        let todo = [
            Some("todo"),
            Some("todo-view"),
            Some("todo-open"),
            Some("todo-close"),
        ];
        assert_eq!(ties("word count count words todo", &todo), [0]);
        assert_eq!(ties("word count count words todo view", &todo), [1]);
        assert_eq!(ties("open word count count words todo", &todo), [2]);
        assert_eq!(ties("word count count words todo close", &todo), [3]);
        assert_eq!(ties("word count count words", &todo), [0, 1, 2, 3]);
        let tools = [Some("a-tools"), Some("b-tools")];
        let ties =
            |said: &str| alike_ties(said, &[("Run checks", tools[0]), ("Run checks", tools[1])]);
        assert_eq!(ties("run checks"), [0, 1]);
        assert_eq!(ties("run a check"), [0, 1], "a is the speaker's");
        assert_eq!(ties("run checks tools"), [0, 1]);
        assert_eq!(ties("run checks a tools"), [0]);
        assert_eq!(ties("run checks b tools"), [1]);
        // An id only of the name's words: the name said is Clew's own.
        let graphs = [("Call Graph", None), ("Call graph", Some("call-graph"))];
        assert_eq!(alike_ties("call graph", &graphs), [0]);
        assert_eq!(alike_ties("open the call graph", &graphs), [0]);
        assert_eq!(alike_ties("call graph call graph", &graphs), [1]);
        assert!(alike_ties("explain the call graph", &graphs).is_empty());
        // A word that turns things, said without the rest of an id: the
        // speaker's, and nothing here is closed or turned off.
        let todo_close =
            |said: &str| alike_ties(said, &[(NAME, Some("todo")), (NAME, Some("todo-close"))]);
        assert!(todo_close("close word count count words").is_empty());
        assert_eq!(todo_close("word count count words todo close"), [1]);
        let off = [("Call Graph", None), ("Call graph", Some("x-off"))];
        assert!(alike_ties("turn off the call graph", &off).is_empty());
        // The name's own such word is the name's, not an id's.
        let lint = |said: &str| {
            alike_ties(
                said,
                &[
                    ("Lint: Show warnings", Some("acme")),
                    ("Lint: Show warnings", Some("acme-show")),
                ],
            )
        };
        assert_eq!(lint("lint show warnings acme"), [0]);
        assert_eq!(lint("lint show warnings acme show"), [1]);
        let minimap = [
            ("View: Show Minimap", None),
            ("View: Show Minimap", Some("show")),
        ];
        assert_eq!(alike_ties("view show minimap", &minimap), [0]);
        assert_eq!(alike_ties("view show minimap show", &minimap), [1]);
        // An id's words as spelled: one close to another id's is not it.
        let spelled = |said: &str, ids: [&str; 2]| {
            alike_ties(said, &[(NAME, Some(ids[0])), (NAME, Some(ids[1]))])
        };
        assert_eq!(
            spelled("word count count words todos", ["todo", "todos"]),
            [1]
        );
        assert_eq!(
            spelled("word count count words todo", ["todo", "todos"]),
            [0]
        );
        assert_eq!(
            spelled("word count count words acme 2", ["acme1", "acme2"]),
            [1]
        );
        assert_eq!(
            spelled("word count count words view", ["view", "views"]),
            [0]
        );
        assert_eq!(
            spelled("word count count words views", ["view", "views"]),
            [1]
        );
        // Two words run together as spelled, though one is close to it.
        assert_eq!(
            spelled("word count count words notes 2", ["notes1", "notes2"]),
            [1]
        );
        assert!(spelled("word count count words notes", ["notes1", "notes2"]).is_empty());
        // The same words in another order: the id said in its order.
        assert_eq!(
            spelled("word count count words acme wc", ["acme-wc", "wc-acme"]),
            [0]
        );
        assert_eq!(
            spelled("word count count words wc acme", ["acme-wc", "wc-acme"]),
            [1]
        );
        assert_eq!(
            spelled("word count count words todo todo", ["todo", "todo-todo"]),
            [1]
        );
        // An id's word the name has too: the id said together, in its
        // order, after the name — wherever the name's own is.
        assert_eq!(
            spelled(
                "word count count words acme count",
                ["acme-count", "count-acme"]
            ),
            [0]
        );
        assert_eq!(
            spelled(
                "word count count words count acme",
                ["acme-count", "count-acme"]
            ),
            [1]
        );
        // Said before the name, its word is placed before the id's next,
        // not on the name's last.
        assert_eq!(
            spelled(
                "count acme word count count words",
                ["acme-count", "count-acme"]
            ),
            [1]
        );
        // Said once, that word is the name's, and the rest of the id the
        // id's: "hide ask tools" is `ask-tools`'s "Ask: Hide".
        let ask = [("Ask: Hide", None), ("Ask: Hide", Some("ask-tools"))];
        assert_eq!(alike_ties("hide ask tools", &ask), [1]);
        assert_eq!(alike_ties("hide ask", &ask), [0]);
    }

    /// A command named by a word that only says "do it" — Run — is named
    /// when its name is said, alone or among more such words; not by one
    /// of them that is not its name, nor by its name with what makes a
    /// request of it. "Run" named nothing: no word of it was left to find.
    #[test]
    fn a_title_of_do_it_words_is_named_when_said_whole() {
        let titles = ["Run", "Run Test", "Fake Run", "Debug", "Call Graph"];
        assert_eq!(command("run", &titles), Some(0));
        assert_eq!(command("Run.", &titles), Some(0));
        assert_eq!(command("please run now", &titles), Some(0));
        assert_eq!(command("run test", &titles), Some(1));
        assert_eq!(command("fake run", &titles), Some(2));
        assert_eq!(command("debug", &titles), Some(3));
        assert_eq!(command("run the call graph", &titles), Some(4));
        assert_eq!(command("start", &titles), None);
        assert_eq!(command("run it", &titles), None);
        assert_eq!(command("run the benchmark", &titles), None);
        assert_eq!(command("", &titles), None);
    }

    /// Endings are cut by letters, not bytes: a doubled letter of two
    /// bytes before "-ing" or "-ed" reads as one, as "running" is "run".
    #[test]
    fn words_of_letters_of_more_than_one_byte_are_read_whole() {
        assert!(near("running", "run"));
        assert!(near("ññing", "ñ"));
        assert!(near("ééed", "é"));
        assert_eq!(command_ties("ééed ññing", &["éé", "ññ ééed"]), [1]);
        assert_eq!(plain_words("Call-Graph…"), "call graph");
    }

    /// A window's worth of titles, as the palette lists them.
    const TITLES: &[&str] = &[
        "Call Graph",
        "Go to File…",
        "Go to Symbol…",
        "Find in Files",
        "Back",
        "Forward",
        "Zoom In",
        "Zoom Out",
        "Go to Definition",
        "Find References",
        "Go to Type Definition",
        "Call Hierarchy",
        "Expand Macro",
        "Explain",
        "Add to Ask",
        "Why Is This Here?",
        "Toggle Breakpoint",
        "Conditional Breakpoint…",
        "Debug: Continue",
        "Debug: Step Over",
        "Debug: Stop",
        "Overview",
        "Stats",
        "Settings",
        "Sidebar: Files",
        "Sidebar: Notes",
        "Sidebar: Progress",
        "Sidebar: Reading Trail",
        "Clear Reading Trail",
        "View: Hide Sidebar",
        "View: Show Context Panel",
        "View: Debug Panel",
        "View: Hide Minimap",
        "View: Show Inlay Hints",
        "Glossary",
        "Skim (Fold Bodies)",
        "Open Folder…",
        "Theme: Light",
        "Theme: Dark",
        "Theme: Match System",
        "Ask: Hide",
        "Find: Close",
        "Debug: Turn Off Hover Evaluation",
        "Find…",
        "Sidebar: Search",
        "Sidebar: Semantic Search",
        "Ask",
        "View Docs",
        "Sidebar: Docs",
        "Go to Top of File",
    ];

    fn said(utterance: &str) -> Option<&'static str> {
        command(utterance, TITLES).map(|i| TITLES[i])
    }

    #[test]
    fn commands_are_found_however_they_are_said() {
        for (utterance, title) in [
            ("Call graph.", "Call Graph"),
            ("Open the call graph", "Call Graph"),
            ("Hey Clew, show me the call graph please.", "Call Graph"),
            ("go to file", "Go to File…"),
            ("Go to definition.", "Go to Definition"),
            ("go to type definition", "Go to Type Definition"),
            ("find references", "Find References"),
            ("Zoom in.", "Zoom In"),
            ("zoom out", "Zoom Out"),
            ("go back", "Back"),
            ("Toggle breakpoint", "Toggle Breakpoint"),
            ("add a breakpoint", "Toggle Breakpoint"),
            ("conditional breakpoint", "Conditional Breakpoint…"),
            ("step over", "Debug: Step Over"),
            ("Continue.", "Debug: Continue"),
            ("stop debugging", "Debug: Stop"),
            ("open settings", "Settings"),
            ("open preferences", "Settings"),
            ("files sidebar", "Sidebar: Files"),
            // The reader's notes, said as theirs or not.
            ("show the notes", "Sidebar: Notes"),
            ("my notes", "Sidebar: Notes"),
            ("show my progress", "Sidebar: Progress"),
            // The trail shown, and the trail emptied: told apart by the verb.
            ("show the reading trail", "Sidebar: Reading Trail"),
            ("reading trail", "Sidebar: Reading Trail"),
            ("clear the reading trail", "Clear Reading Trail"),
            ("Clear reading trail.", "Clear Reading Trail"),
            ("hide the sidebar", "View: Hide Sidebar"),
            ("show the context panel", "View: Show Context Panel"),
            ("Hide the mini map.", "View: Hide Minimap"),
            ("turn on inlay hints", "View: Show Inlay Hints"),
            ("debug panel", "View: Debug Panel"),
            ("skim", "Skim (Fold Bodies)"),
            ("skim, fold bodies", "Skim (Fold Bodies)"),
            ("Dark mode.", "Theme: Dark"),
            ("switch to the light theme", "Theme: Light"),
            ("match system theme", "Theme: Match System"),
            ("Why is this here?", "Why Is This Here?"),
            ("open folder", "Open Folder…"),
            ("expand the macro", "Expand Macro"),
            // A title that is only its category and a verb: the category said.
            ("hide ask", "Ask: Hide"),
            ("Close Ask.", "Ask: Hide"),
            ("close find", "Find: Close"),
            (
                "turn off hover evaluation",
                "Debug: Turn Off Hover Evaluation",
            ),
            // Equally well said: the title that says no more than was said.
            ("find", "Find…"),
            ("search sidebar", "Sidebar: Search"),
            ("semantic search", "Sidebar: Semantic Search"),
            ("ask", "Ask"),
            ("add to ask", "Add to Ask"),
            ("view docs", "View Docs"),
            ("docs sidebar", "Sidebar: Docs"),
            // "of" heard as another small word, or not said.
            ("to, go to the top on the file,", "Go to Top of File"),
            ("go to the top of the file", "Go to Top of File"),
            ("go to the top file", "Go to Top of File"),
            ("go to ask", "Ask"),
            ("switch to ask", "Ask"),
        ] {
            assert_eq!(said(utterance), Some(title), "{utterance:?}");
        }
    }

    /// The app itself is no word of a command: "change the app's theme to
    /// dark" is the theme; "click" before a name presses it.
    #[test]
    fn the_app_and_a_click_say_nothing_more() {
        assert_eq!(said("change the app's theme to dark"), Some("Theme: Dark"));
        assert_eq!(
            said("set the application theme to light"),
            Some("Theme: Light")
        );
        assert_eq!(said("click glossary"), Some("Glossary"));
        assert_eq!(said("press the call graph"), Some("Call Graph"));
    }

    /// "debugging" is "debug" to the speaker, and so to the matcher.
    #[test]
    fn a_word_is_matched_by_its_stem_or_one_slip() {
        assert!(near("files", "file"));
        assert!(near("hierarchies", "hierarchy"));
        assert!(near("minimab", "minimap"));
        assert!(!near("map", "mat"), "too short to guess");
        assert!(near("debugging", "debug"));
        assert!(near("zoomed", "zoom"));
        assert!(!near("glossary", "gloss"));
        assert!(edits_at_most_one(
            &"definition".chars().collect::<Vec<_>>(),
            &"defnition".chars().collect::<Vec<_>>()
        ));
    }

    /// "All" is a word of some titles: "explain all" is not "Explain".
    #[test]
    fn all_is_a_word_of_its_own() {
        let titles = ["Explain", "Explain All"];
        assert_eq!(command("explain all", &titles), Some(1));
        assert_eq!(command("explain", &titles), Some(0));
        assert_eq!(command("find all references", TITLES), None);
    }

    #[test]
    fn requests_are_left_for_the_agent() {
        // "of" where a title has none is a request's word.
        assert_eq!(command("explain all of this", &["Explain All"]), None);
        assert_eq!(command("explain all", &["Explain All"]), Some(0));
        assert_eq!(
            command(
                "summaries of this outline",
                &["View: Hide Outline Summaries"]
            ),
            None
        );
        for utterance in [
            "explain the call graph",
            "what does this function do",
            "find where the config is loaded",
            "open the file that defines the parser",
            "zoom",
            "show",
            "",
            "um",
        ] {
            assert_eq!(said(utterance), None, "{utterance:?}");
        }
    }

    /// "close" and "hide" never run a command that shows, nor "show" one
    /// that hides.
    #[test]
    fn show_and_hide_must_agree() {
        assert_eq!(said("close the call graph"), None);
        assert_eq!(said("show the minimap"), None, "only Hide is listed");
        assert_eq!(said("hide the context panel"), None, "only Show is listed");
        assert_eq!(said("turn off inlay hints"), None);
        // "Close" in a title is a hide, as said.
        assert_eq!(said("open find"), Some("Find…"), "opened, not closed");
        assert_eq!(said("turn on hover evaluation"), None);
    }

    /// Two titles that fit equally well run neither.
    #[test]
    fn a_tie_runs_nothing() {
        let titles = ["Sidebar: Files", "Find: Files"];
        assert_eq!(command("files", &titles), None);
        // Said with its category, one wins.
        assert_eq!(command("sidebar files", &titles), Some(0));
        // An exact word beats a near one.
        assert_eq!(
            command("files", &["Go to File…", "Sidebar: Files"]),
            Some(1)
        );
        assert_eq!(command("file", &["Go to File…", "Sidebar: Files"]), Some(0));
    }

    /// Two titles of the same words, equally well said: the one whose words
    /// were said in its order.
    #[test]
    fn words_said_in_a_titles_order_name_it() {
        let titles = ["JSON to YAML", "YAML to JSON"];
        assert_eq!(command_ties("json to yaml", &titles), [0]);
        assert_eq!(command_ties("yaml to json", &titles), [1]);
        let titles = ["Toggle Bookmark", "Bookmark: Toggle"];
        assert_eq!(command_ties("toggle bookmark", &titles), [0]);
        assert_eq!(command_ties("toggle the bookmark", &titles), [0]);
        assert_eq!(command_ties("bookmark toggle", &titles), [1]);
        // Close to its words, as a speech model spells them, as well.
        assert_eq!(command_ties("toggle bookmarks", &titles), [0]);
    }
}
