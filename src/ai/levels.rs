//! What the model writes of a project's levels — how each works
//! ([`crate::archhow`]), the route across each ([`crate::roadplan`]) — kept
//! by the level's key in the project's store, a file for each kind.

use std::collections::BTreeMap;
use std::path::Path;

use clew_core::kept::{self, Kept};
use clew_core::statefile::StoreError;
use serde::{Deserialize, Serialize};

/// What one file keeps: each level's, by its key.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Levels<T> {
    levels: BTreeMap<String, T>,
}

/// What is kept in `store` of the project's levels: nothing where nothing
/// has been written, and why not where there is a file this clew must leave
/// alone.
pub fn load<T>(store: &Path) -> Result<BTreeMap<String, T>, StoreError>
where
    Levels<T>: Kept + Default,
{
    Ok(kept::load::<Levels<T>>(store)?.unwrap_or_default().levels)
}

/// Keep `written` as the level `key`'s, beside what other windows wrote of
/// other levels, and what of `mine` a write that failed left out: what this
/// window goes on with. Its own copy, written whole, dropped the levels
/// another window had paid for since it was read.
pub fn keep<T>(
    store: &Path,
    mine: BTreeMap<String, T>,
    key: String,
    written: T,
) -> (BTreeMap<String, T>, std::io::Result<()>)
where
    Levels<T>: Kept + Default,
{
    let (kept, saved) = kept::edit(store, Levels::default(), |kept: &mut Levels<T>| {
        for (key, written) in mine {
            kept.levels.entry(key).or_insert(written);
        }
        kept.levels.insert(key, written);
    });
    (kept.levels, saved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archhow::Written;

    fn level(how: &str) -> Written {
        Written {
            how: vec![how.into()],
            hash: 7,
            ..Written::default()
        }
    }

    /// Two windows on one project each keep what they had written, and what
    /// could not be saved is with the next.
    #[test]
    fn what_each_window_writes_is_kept() {
        let dir = clew_core::testutil::TempDir::new("levels-kept");
        assert!(load::<Written>(&dir).unwrap().is_empty());
        let (one, saved) = keep(&dir, BTreeMap::new(), "system".into(), level("It works."));
        saved.unwrap();
        // The other window read the store before that.
        let (two, saved) = keep(&dir, BTreeMap::new(), "g:Auth".into(), level("It asks."));
        saved.unwrap();
        assert_eq!(two.len(), 2);
        assert_eq!(load(&dir).unwrap(), two);
        let mut mine = one;
        mine.insert("g:Unsaved".into(), level("It waits."));
        let (all, saved) = keep(&dir, mine, "system".into(), level("It works well."));
        saved.unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(all["system"], level("It works well."));
        assert_eq!(load(&dir).unwrap(), all);
    }

    /// Over a file this clew must leave alone nothing is written: what it
    /// has written is the window's alone.
    #[test]
    fn a_later_clews_levels_are_left_alone() {
        let dir = clew_core::testutil::TempDir::new("levels-later");
        let file = dir.join(Levels::<Written>::FILE);
        let later = r#"{"format":2,"levels":[]}"#;
        std::fs::write(&file, later).unwrap();
        assert!(load::<Written>(&dir).is_err());
        let mine = BTreeMap::from([("system".to_string(), level("It works."))]);
        let (all, saved) = keep(&dir, mine, "g:Auth".into(), level("It asks."));
        assert!(saved.is_err());
        assert_eq!(all.len(), 2);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), later);
    }
}
