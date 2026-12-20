//! What is pressed on a plugin's pages and views while a command of it runs,
//! and what comes of a run whose page was left meanwhile.
//!
//! As on the web, the next link pressed, or Back, lets go of a page still on
//! its way. What changes something is no page on its way: it is run to its
//! end, and what is pressed meanwhile waits for it, each in its turn.

use super::*;

/// The most that waits: one more is told that a command is still running.
const MOST: usize = 8;

/// A command to run, and the page it was pressed on
/// ([`PluginPage::serial`]), where it was on one.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Press {
    pub(crate) run: Again,
    pub(crate) on: Option<u64>,
}

/// The run under way as a press, and what waits for its end.
#[derive(Debug, Default)]
pub(crate) struct Presses {
    /// The page it was pressed on.
    pub(super) on: Option<u64>,
    /// It is not wanted any more: told to stop, and nothing of it is shown
    /// or said.
    pub(super) let_go: bool,
    /// It waited for one that failed, which still stands when it is done.
    pub(super) after_failure: bool,
    /// What waits, in the order pressed.
    pub(crate) waiting: VecDeque<Press>,
}

/// Where the page a run gives back goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Goes {
    /// On screen.
    Shown,
    /// In the place of the page it was pressed on, wherever that one is kept,
    /// where it is the same page: it was left since, or what was pressed
    /// since is on its way.
    Kept(Option<u64>),
}

impl Again {
    /// Whether `input` is what its command is given: nothing is as good as
    /// no words.
    pub(crate) fn is_given(&self, input: Option<&str>) -> bool {
        self.input.as_deref().unwrap_or("") == input.unwrap_or("")
    }

    /// Whether `other` is the same press, made once more.
    fn is(&self, other: &Again) -> bool {
        (&self.id, &self.command, self.at) == (&other.id, &other.command, other.at)
            && self.is_given(other.input.as_deref())
    }
}

impl Presses {
    /// Whether `run` may wait for the one under way: one that only shows
    /// something does in place of another that does.
    pub(super) fn has_room_for(&self, run: &Again) -> bool {
        let stays = |press: &&Press| !(run.shows && press.run.shows);
        self.waiting.iter().filter(stays).count() < MOST
    }

    /// `press`, made while `running` is under way, waits for its end.
    /// `true`: what is under way is let go for it, and is to stop.
    fn wait(&mut self, press: Press, running: &Again) -> bool {
        // Pressed twice, it is wanted once.
        match self.waiting.back_mut() {
            Some(last) if last.run.is(&press.run) => {
                last.on = press.on;
                return false;
            }
            None if !self.let_go && running.is(&press.run) => {
                self.on = press.on;
                return false;
            }
            _ => {}
        }
        let shows = press.run.shows;
        if shows {
            self.waiting.retain(|waiting| !waiting.run.shows);
        }
        self.waiting.push_back(press);
        let stops = shows && running.shows && !self.let_go;
        self.let_go |= stops;
        stops
    }

    /// `shown` is the page on screen. What was pressed on another, and only
    /// shows something, is not waited for any more; `true`: nor is
    /// `running`, under way, which is to stop.
    fn left(&mut self, shown: Option<u64>, running: &Again) -> bool {
        let left = |on: Option<u64>| on.is_some() && on != shown;
        self.waiting
            .retain(|press| !(press.run.shows && left(press.on)));
        let stops = running.shows && left(self.on) && !self.let_go;
        self.let_go |= stops;
        stops
    }

    /// Where the page of the run under way goes as it ends with `shown` on
    /// screen.
    pub(super) fn goes(&self, shown: Option<u64>) -> Goes {
        let left = self.on.is_some() && self.on != shown;
        match left || self.waiting.iter().any(|press| press.run.shows) {
            true => Goes::Kept(self.on),
            false => Goes::Shown,
        }
    }
}

impl Plugins {
    /// The run whose page is awaited: the last pressed that only shows
    /// something, or the one under way.
    pub(crate) fn awaited(&self) -> Option<&Again> {
        let mut waiting = self.presses.waiting.iter().rev().map(|press| &press.run);
        let under_way = self.running_again.as_ref();
        waiting
            .find(|run| run.shows)
            .or(under_way.filter(|_| !self.presses.let_go))
    }

    /// Tell the run under way to stop.
    pub(super) fn stop_run(&self) {
        if let Some(stop) = &self.stop {
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

impl App {
    /// The page on screen, as a press on it is told by.
    pub(super) fn page_shown(&self) -> Option<u64> {
        self.proj.plugin_page.as_ref().map(|page| page.serial)
    }

    /// `press` waits for the run under way, which is of its own plugin. It is
    /// of the file, the line and the selection it was pressed over, whatever
    /// is open once it is run.
    pub(super) fn wait_in_line(&mut self, mut press: Press) {
        if press.run.context.is_none() {
            let over = self.invocation(press.run.input.clone(), press.run.at);
            press.run.context = Some(over);
        }
        let Some(running) = &self.plugins.running_again else {
            return;
        };
        if self.plugins.presses.wait(press, running) {
            self.plugins.stop_run();
        }
    }

    /// What was pressed on a page and only shows another is wanted while that
    /// page is there: Back, its × or a file opened since is what is wanted
    /// now. Looked at after every update, as there are many ways to leave one.
    pub(crate) fn sync_presses(&mut self) {
        let shown = self.page_shown();
        if let Some(running) = &self.plugins.running_again
            && self.plugins.presses.left(shown, running)
        {
            self.plugins.stop_run();
        }
    }

    /// Run the first of what waits, now that the run it waited for has ended
    /// (`failed`: and said why it failed). What that one said stays: it was
    /// said a moment ago.
    pub(super) fn run_next(&mut self, failed: bool) -> Task<Message> {
        if self.plugins.running.is_some() {
            return Task::none();
        }
        let Some(press) = self.plugins.presses.waiting.pop_front() else {
            return Task::none();
        };
        let said = self.status.clone();
        let run = self.run_plugin(press);
        match self.plugins.running.is_some() {
            true => {
                self.status = said;
                self.plugins.presses.after_failure = failed;
            }
            // Why it could not start is said, and stands for the others.
            false => self.plugins.presses.waiting.clear(),
        }
        run
    }

    /// `page`, given back by what was pressed on page `on`, takes the place
    /// of the same page where that is kept, pressed on or run just so: on
    /// screen, behind a file a row of it opened, or among the pages gone
    /// through. Another part of it on screen is shown anew: what was changed
    /// is on that too.
    pub(super) fn renew_page(&mut self, on: Option<u64>, mut page: PluginPage) {
        let shown = self.proj.plugin_page.iter_mut();
        let kept = shown.chain(self.proj.last_plugin_page.iter_mut());
        let mut kept = kept.chain(self.proj.page_trail.pages());
        let run_so = |old: &PluginPage| match (&old.again, &page.again) {
            (Some(old), Some(now)) => old.is(now),
            _ => false,
        };
        let same = |old: &&mut PluginPage| {
            let its = Some(old.serial) == on || run_so(old);
            its && page.is_titled_as(old) && !page.is_another_part(old)
        };
        if let Some(old) = kept.find(same) {
            let its_own = old.again == page.again;
            page.keep_choices(old, its_own);
            page.serial = old.serial;
            page.down = old.down;
            *old = page;
            return;
        }
        drop(kept);
        let shown = self.proj.plugin_page.as_ref();
        let part = shown.filter(|shown| page.is_titled_as(shown));
        let Some((run, on)) = part.and_then(|part| Some((part.again.clone()?, part.serial))) else {
            return;
        };
        let presses = &mut self.plugins.presses;
        if run.shows && !presses.waiting.iter().any(|press| press.run.shows) {
            presses.waiting.push_front(Press { run, on: Some(on) });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row's command `command`, given `input`, that only `shows` something
    /// or changes something; pressed on page 1.
    fn press(command: &str, input: &str, shows: bool) -> Press {
        Press {
            run: Again {
                id: "markets".into(),
                command: command.into(),
                input: Some(input.into()),
                at: None,
                context: None,
                row: true,
                shows,
            },
            on: Some(1),
        }
    }

    fn waits(presses: &Presses) -> Vec<&str> {
        let waiting = presses.waiting.iter();
        waiting.map(|press| press.run.command.as_str()).collect()
    }

    /// Of pages pressed one after another the last is wanted; what changes
    /// something is neither stopped nor dropped, and is done in its turn.
    #[test]
    fn the_last_page_pressed_is_the_one_wanted() {
        let page = press("stock", "a", true);
        let mut line = Presses {
            on: page.on,
            ..Presses::default()
        };
        assert!(!line.wait(press("watch", "a", false), &page.run));
        assert!(line.wait(press("stock", "b", true), &page.run), "let go");
        assert_eq!(waits(&line), ["watch", "stock"]);
        // Told to stop once; the page pressed after that one takes its place.
        assert!(!line.wait(press("market", "", true), &page.run));
        assert_eq!(waits(&line), ["watch", "market"]);
        // Nothing of what changes something is let go for a page.
        let star = press("watch", "b", false);
        let mut line = Presses::default();
        assert!(!line.wait(press("stock", "b", true), &star.run));
        assert!(!line.let_go);
        assert_eq!(line.goes(None), Goes::Kept(None), "its page comes next");
    }

    /// Pressed twice, it is wanted once; after another, or once it was let
    /// go, it is wanted again.
    #[test]
    fn a_press_made_twice_is_one() {
        let star = press("watch", "a", false);
        let mut line = Presses::default();
        assert!(!line.wait(star.clone(), &star.run));
        assert!(line.waiting.is_empty());
        for _ in 0..3 {
            line.wait(press("add", "", false), &star.run);
        }
        line.wait(star.clone(), &star.run);
        assert_eq!(waits(&line), ["add", "watch"]);
        // Nothing given, and no words, are the same.
        let mut bare = press("watch", "", false);
        bare.run.input = None;
        assert!(bare.run.is(&press("watch", "", false).run));

        let page = press("stock", "a", true);
        let mut line = Presses {
            let_go: true,
            ..Presses::default()
        };
        assert!(!line.wait(page.clone(), &page.run), "it was told before");
        assert_eq!(waits(&line), ["stock"]);
    }

    /// So many wait at the most, and a page always may: it takes the place
    /// of the one before it.
    #[test]
    fn only_so_many_wait() {
        let star = press("watch", "", false);
        let mut line = Presses::default();
        for n in 0..MOST - 1 {
            line.wait(press("watch", &n.to_string(), false), &star.run);
        }
        line.wait(press("stock", "a", true), &star.run);
        assert!(!line.has_room_for(&press("watch", "z", false).run));
        assert!(line.has_room_for(&press("stock", "b", true).run));
    }

    /// A page is wanted while the one it was pressed on is shown. What
    /// changes something is done all the same, and takes no place of what is
    /// read now.
    #[test]
    fn what_was_pressed_on_a_page_left_is_not_shown() {
        let page = press("stock", "a", true);
        let star = press("watch", "a", false);
        let mut line = Presses {
            on: Some(1),
            ..Presses::default()
        };
        line.wait(star.clone(), &page.run);
        assert!(!line.left(Some(1), &page.run), "still there");
        assert!(line.left(Some(2), &page.run));
        assert!(!line.left(None, &page.run), "told once");
        assert_eq!(waits(&line), ["watch"]);

        let mut line = Presses {
            on: Some(1),
            ..Presses::default()
        };
        assert_eq!(line.goes(Some(1)), Goes::Shown);
        line.wait(page, &star.run);
        assert!(!line.left(None, &star.run) && line.waiting.is_empty());
        assert_eq!(line.goes(None), Goes::Kept(Some(1)));
        // Pressed in the sidebar, or asked for in the palette: no page of it
        // is left.
        let mut line = Presses::default();
        assert!(!line.left(Some(3), &press("market", "", true).run));
        assert_eq!(line.goes(Some(3)), Goes::Shown);
    }
}
