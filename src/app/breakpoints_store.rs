//! The breakpoints a reader set in a project, kept between runs of clew.
//!
//! They were held in memory only, so every restart dropped them — a
//! conditional breakpoint typed in yesterday was gone today. They are the
//! reader's, not the repository's, so they live beside the project's other
//! derived files in clew's own data directory (`clew_core::derived::dir`,
//! keyed by host and root), never in the project's `.clew/`: a remote
//! project keeps them exactly as a local one does.
//!
//! Each change is made to the file as it stands, one line at a time
//! ([`kept::edit`]): a window writing its own list whole dropped the
//! breakpoints another window had set since it opened the project.

use std::path::Path;

use clew_core::kept::{self, Format, Kept};
use clew_core::statefile::StoreError;
use serde::{Deserialize, Serialize};

use crate::app::model::Bp;
use crate::app::prelude::*;
use crate::*;

/// One kept breakpoint: where, by the project-relative path, and when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Saved {
    pub(crate) rel: String,
    /// 1-based, as the gutter numbers it.
    pub(crate) line: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) condition: Option<String>,
}

/// The file, in the project's derived directory.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct BreakpointsFile {
    breakpoints: Vec<Saved>,
}

impl Kept for BreakpointsFile {
    const FILE: &'static str = "breakpoints.json";
    const FORMAT: Format = Format {
        told_by: &["rel", "line"],
        ..Format::numbered_in("version")
    };
}

/// The breakpoints kept in `dir`: none where there are none yet, and why not
/// where there is a file this clew must leave alone. An entry whose path
/// would leave the project is not shown.
pub(crate) fn load(dir: &Path) -> Result<Vec<Saved>, StoreError> {
    let kept = kept::load::<BreakpointsFile>(dir)?.unwrap_or_default();
    Ok(kept
        .breakpoints
        .into_iter()
        .filter(|s| s.line > 0 && clew_core::statefile::safe_rel(&s.rel))
        .collect())
}

/// Make the kept breakpoint at `rel:line` what `now` says — there, with its
/// condition, or gone — in the file as it stands.
pub(super) fn edit(
    dir: &Path,
    rel: &str,
    line: usize,
    now: Option<Option<String>>,
) -> std::io::Result<()> {
    let change = |kept: &mut BreakpointsFile| {
        let list = &mut kept.breakpoints;
        list.retain(|s| !(s.rel == rel && s.line == line));
        if let Some(condition) = now {
            list.push(Saved {
                rel: rel.to_string(),
                line,
                condition,
            });
        }
        list.sort_by(|a, b| a.rel.cmp(&b.rel).then(a.line.cmp(&b.line)));
    };
    kept::edit(dir, BreakpointsFile::default(), change).1
}

impl App {
    /// Keep the breakpoint at `path:line` as it now is in this window — set
    /// (with its condition) or cleared. A file outside the project, or a
    /// project without a data directory, keeps it for this run only.
    pub(crate) fn keep_breakpoint(&mut self, path: &Path, line: usize) {
        let (Some(dir), Some(root)) = (
            self.proj.derived_dir.clone(),
            self.proj.project.as_ref().map(|p| p.root.clone()),
        ) else {
            return;
        };
        let Ok(rel) = path.strip_prefix(&root) else {
            return;
        };
        let rel = clew_core::rel_string(rel);
        let now = self
            .debug
            .breakpoints
            .get(path)
            .and_then(|file| file.get(&line))
            .map(|bp| bp.condition.clone());
        if let Err(e) = edit(&dir, &rel, line, now) {
            self.status = tr!(
                "Could not save the breakpoints ({error}). They'll last only for this session.",
                error = crate::i18n::message(&e.to_string())
            );
        }
    }

    /// Set again the breakpoints kept for the project just opened. One this
    /// window already has keeps its own state. A file that cannot be used is
    /// said with the project's others (`on_project_state_loaded`).
    pub(crate) fn restore_breakpoints(&mut self) {
        let (Some(dir), Some(root)) = (
            self.proj.derived_dir.clone(),
            self.proj.project.as_ref().map(|p| p.root.clone()),
        ) else {
            return;
        };
        let saved = match load(&dir) {
            Ok(saved) => saved,
            Err(e) => {
                let file = dir.join(BreakpointsFile::FILE);
                self.proj.inflight.unused.add(&file, &e);
                return;
            }
        };
        for saved in saved {
            self.debug
                .breakpoints
                .entry(root.join(&saved.rel))
                .or_default()
                .entry(saved.line)
                .or_insert_with(|| Bp {
                    condition: saved.condition,
                    ..Bp::default()
                });
        }
    }
}
