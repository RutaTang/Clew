//! Chinese in its two scripts, read as one.
//!
//! The speech model writes what it hears in either, whichever the reader
//! reads, and the Chinese voice knows its words in Simplified alone. So what
//! is said is compared, and read aloud, in Simplified; what is shown is never
//! changed.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::OnceLock;

/// Each Traditional character and the Simplified one for it, as Unicode's
/// own transform (`Hant-Hans`) pairs them (`assets/licenses/UNICODE.md`).
const PAIRS: &str = include_str!("traditional.txt");

/// What 著 stands before or after where it is the word for a book and for
/// being known (著名, 顯著), written so in both scripts; elsewhere it is the
/// 着 of 看着.
const AFTER_ZHU: &str = "名作者稱称述書书錄录";
const BEFORE_ZHU: &str = "顯显原編编專专論论巨譯译合遺遗";

/// `text` with its Traditional characters as Simplified ones, each for each:
/// as many characters, in the same places. Text in neither script, and text
/// in Simplified already, is as it was.
pub fn simplified(text: &str) -> Cow<'_, str> {
    static TABLE: OnceLock<HashMap<char, char>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        PAIRS
            .split_whitespace()
            .filter_map(|pair| {
                let mut chars = pair.chars();
                Some((chars.next()?, chars.next()?))
            })
            .collect()
    });
    if !text.chars().any(|c| table.contains_key(&c)) {
        return Cow::Borrowed(text);
    }
    let chars: Vec<char> = text.chars().collect();
    let near = |at: Option<usize>, these: &str| {
        at.and_then(|at| chars.get(at))
            .is_some_and(|c| these.contains(*c))
    };
    let out = chars.iter().enumerate().map(|(i, c)| match c {
        '著' if near(Some(i + 1), AFTER_ZHU) || near(i.checked_sub(1), BEFORE_ZHU) => '著',
        // 乾坤, the one word Simplified keeps it in.
        '乾' if near(Some(i + 1), "坤") => '乾',
        c => *table.get(c).unwrap_or(c),
    });
    Cow::Owned(out.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn traditional_is_read_as_simplified() {
        assert_eq!(
            simplified("這個函式會讀取設定檔，然後傳回 `total`。"),
            "这个函式会读取设定档，然后传回 `total`。"
        );
        assert_eq!(simplified("銀行、音樂、重複"), "银行、音乐、重复");
        assert_eq!(simplified("開啟呼叫圖"), "开启呼叫图");
    }

    /// A character with two words to it is told by what it stands beside.
    #[test]
    fn a_character_both_scripts_write_keeps_its_word() {
        assert_eq!(simplified("它帶著著名的標記"), "它带着著名的标记");
        assert_eq!(simplified("顯著"), "显著");
        assert_eq!(simplified("显著地，著名的"), "显著地，著名的");
        assert_eq!(simplified("乾淨，乾坤"), "干净，乾坤");
    }

    /// Simplified Chinese, and every other language, is left as it is:
    /// borrowed, not built again.
    #[test]
    fn what_is_not_traditional_is_left_alone() {
        for text in [
            "",
            "open the overview",
            "打开调用图，然后继续。",
            "함수를 열어 줘",
        ] {
            assert!(matches!(simplified(text), Cow::Borrowed(t) if t == text));
        }
    }

    /// Each pair is two characters, a Traditional one named once, and none
    /// leads on to another: read once, it is read for good.
    #[test]
    fn the_pairs_are_whole() {
        let pairs: Vec<Vec<char>> = PAIRS
            .split_whitespace()
            .map(|p| p.chars().collect())
            .collect();
        assert!(pairs.len() > 2000);
        let from: std::collections::HashSet<char> = pairs.iter().map(|p| p[0]).collect();
        assert_eq!(from.len(), pairs.len());
        for pair in &pairs {
            assert_eq!(pair.len(), 2, "{pair:?}");
            assert!(!from.contains(&pair[1]), "{pair:?}");
        }
    }
}
