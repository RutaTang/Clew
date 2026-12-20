//! The plugin pages gone through to the one shown: Back and Forward go
//! along them while one is, as they go along the files read while none is.
//! A market, a stock of it, another stock: each page took the place of the
//! one it was come to from, and nothing led back.

use super::*;

/// The most pages kept either way: each may be of thousands of rows.
const KEPT: usize = 12;

/// The pages before the one shown, the nearest last, and those gone back
/// from, likewise.
#[derive(Debug, Clone, Default)]
pub struct PageTrail {
    before: Vec<PluginPage>,
    after: Vec<PluginPage>,
}

impl PageTrail {
    /// `page` is left for another, come to from it.
    pub(super) fn left(&mut self, page: PluginPage) {
        self.after.clear();
        self.before.push(page);
        if self.before.len() > KEPT {
            self.before.remove(0);
        }
    }

    pub(crate) fn can(&self, forward: bool) -> bool {
        match forward {
            true => !self.after.is_empty(),
            false => !self.before.is_empty(),
        }
    }

    /// The page before `shown`, or after it, in whose place `shown` is kept.
    fn step(&mut self, shown: PluginPage, forward: bool) -> Result<PluginPage, Box<PluginPage>> {
        let (from, to) = match forward {
            true => (&mut self.after, &mut self.before),
            false => (&mut self.before, &mut self.after),
        };
        match from.pop() {
            Some(page) => {
                to.push(shown);
                Ok(page)
            }
            None => Err(Box::new(shown)),
        }
    }

    /// Every page kept, to be shown anew.
    pub(super) fn pages(&mut self) -> impl Iterator<Item = &mut PluginPage> {
        self.before.iter_mut().chain(&mut self.after)
    }

    /// Forget every page of plugin `id`, which is gone.
    pub(super) fn forget(&mut self, id: &str) {
        self.before.retain(|page| page.id != id);
        self.after.retain(|page| page.id != id);
    }
}

impl App {
    /// Whether Back (or `forward`) goes to another plugin page: one is
    /// shown, and was come to from it.
    pub(crate) fn can_step_pages(&self, forward: bool) -> bool {
        self.proj.page_trail.can(forward)
            && matches!(
                crate::ui::pane_cover(self),
                Some(crate::ui::PaneCover::Plugin(_))
            )
    }

    /// Go to the plugin page before the one shown, or after it: once it is
    /// noted how far down this one is left.
    pub(crate) fn go_along_pages(&self, forward: bool) -> Task<Message> {
        let step = Message::Plugin(PluginMsg::StepPages(forward));
        self.note_how_far_down().chain(Task::done(step))
    }

    /// Show the plugin page before the one shown, or after it, as it was
    /// left: what was chosen on it, and how far down it was.
    pub(super) fn step_pages(&mut self, forward: bool) -> Task<Message> {
        let Some(shown) = self.proj.plugin_page.take() else {
            return Task::none();
        };
        let page = match self.proj.page_trail.step(shown, forward) {
            Ok(page) => page,
            Err(shown) => *shown,
        };
        let y = page.down;
        self.show_plugin_page(page);
        iced::widget::operation::scroll_to(
            crate::ui::page_scroll_id(),
            iced::widget::scrollable::AbsoluteOffset { x: 0.0, y },
        )
    }

    /// Ask how far down the page shown is, before what is run from it takes
    /// its place.
    pub(super) fn note_how_far_down(&self) -> Task<Message> {
        match self.proj.plugin_page.is_some() {
            true => crate::ui::how_far_down(crate::ui::page_scroll_id())
                .map(|down| Message::Plugin(PluginMsg::PageDown(down))),
            false => Task::none(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clew_plugin::runtime::{Action, Board, Choice, Panel, PanelColumn, PanelRow};

    /// The page of a stock: `part` of its two is chosen, over `panels`, each
    /// with a search of its own.
    fn page(part: &str, panels: &[&str]) -> PluginPage {
        let choice = |title: &str| Choice {
            title: title.into(),
            action: Action::default(),
            chosen: title == part,
        };
        let panel = |title: &&str| Panel {
            title: title.to_string(),
            search: format!("Search {title}"),
            ..Panel::default()
        };
        let column = PanelColumn {
            panels: panels.iter().map(panel).collect(),
            ..PanelColumn::default()
        };
        let row = PanelRow {
            columns: vec![column],
            ..PanelRow::default()
        };
        let view = View {
            title: "Moutai".into(),
            board: Some(Board {
                choices: vec![choice("Overview"), choice("Holders")],
                rows: vec![row],
                ..Board::default()
            }),
            ..View::default()
        };
        PluginPage::new("markets".into(), "Markets".into(), view)
    }

    /// Other panels under another choice are another part of the page: it
    /// begins at its top. The same ones under it, or others under the same
    /// one (a day with nothing in one of them), are not.
    #[test]
    fn another_part_of_a_page_is_told_from_the_same_one() {
        let overview = page("Overview", &["Price", "News"]);
        assert!(page("Holders", &["Largest Holders", "Trades"]).is_another_part(&overview));
        assert!(!page("Holders", &["Price", "News"]).is_another_part(&overview));
        assert!(!page("Overview", &["Price"]).is_another_part(&overview));
        assert!(!page("Overview", &["Price", "News"]).is_another_part(&overview));
    }

    /// What is typed in a panel's search stays with that panel, wherever it
    /// is now, and goes to no other that is in its place.
    #[test]
    fn what_is_typed_in_a_panel_stays_with_it() {
        let mut before = page("Overview", &["Price", "News"]);
        before.narrowed.insert(1, "bank".into());
        before.narrowed.insert(7, "of none".into());
        let kept = |part: &str, panels: &[&str]| {
            let mut now = page(part, panels);
            now.keep_choices(&before, true);
            now.narrowed
        };
        let at = |n: usize| HashMap::from([(n, "bank".to_string())]);
        assert_eq!(kept("Overview", &["Price", "News"]), at(1));
        assert_eq!(kept("Overview", &["News"]), at(0));
        assert!(kept("Holders", &["Largest Holders", "Trades"]).is_empty());
    }
}
