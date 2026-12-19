//! The PDF a run makes of a document, shown beside its source.

use std::path::{Path, PathBuf};

use clew_core::typeset;
use iced::Task;

use super::whole::is_pdf;
use crate::editor::pdf;
use crate::{App, EditorMsg, Message, ui};

impl App {
    /// The PDF the run on screen made of a document: named by its last
    /// line, which says one only where it is there — after errors too.
    pub(super) fn made_pdf(&self) -> Option<PathBuf> {
        self.debug.plan.as_ref()?.document()?;
        let root = &self.proj.project.as_ref()?.root;
        let said = self.debug.session.as_ref()?.output.iter().rev();
        let mut lines = said.flat_map(|(_, text)| text.lines().rev());
        let last = lines.find(|line| !line.trim().is_empty())?;
        Some(root.join(typeset::pdf_named(last)?))
    }

    /// A run ended. The PDF it made of a document is shown beside the
    /// source, which the reader stays in: in the half that shows one, else
    /// in the other half, opened for it. Shown already, it is read again.
    /// A reader who has gone to a page over the code since, or has another
    /// run on screen, is not brought back to it.
    pub(crate) fn show_made_pdf(&mut self) -> Task<Message> {
        let Some(pdf) = self.made_pdf() else {
            return Task::none();
        };
        let panes = if self.proj.split { 2 } else { 1 };
        let pane_of = |shows: &dyn Fn(&Path) -> bool| {
            let mut panes = self.proj.panes[..panes].iter();
            panes.position(|pane| pane.as_ref().is_some_and(|v| shows(&v.abs)))
        };
        let shown = pane_of(&|file| file == pdf);
        let drawn = pane_of(&is_pdf);
        if let Some(pane) = shown {
            return self.read_again(pane, pdf);
        }
        let page = ui::pane_cover(self).map(|page| page.names());
        if self.debug_off_screen || (page.is_some() && page != self.debug.ran_over) {
            return Task::none();
        }
        if !pdf::DRAWN {
            // No PDF is drawn here: the application kept for them shows it.
            return self.update(Message::Editor(EditorMsg::OpenInApp(pdf)));
        }
        if self.active_viewer().is_none() {
            return self.open_file(pdf, None, true);
        }
        self.put_away_page();
        let other = if self.proj.split {
            1 - self.proj.active.min(1)
        } else {
            1
        };
        self.load_into(drawn.unwrap_or(other), pdf, None)
    }

    /// Read `file`, which `pane` shows, again: it has changed.
    fn read_again(&mut self, pane: usize, file: PathBuf) -> Task<Message> {
        match self.project_rel(&file).filter(|_| self.server.is_up()) {
            Some(rel) => {
                self.request_file_refresh(&rel);
                Task::none()
            }
            None => self.load_into(pane, file, None),
        }
    }
}
