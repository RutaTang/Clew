//! A data file in a pane — rows and columns, or a tree of JSON — and what
//! the reader does with it ([`crate::editor::data`]): picked cells, sorted
//! columns, opened values, copied ones. What is drawn is `ui::datatable`'s
//! and `ui::datatree`'s.

use clew_core::jsontree::Id;
use clew_core::search::{PreviewMatcher, SearchOptions};

use crate::app::prelude::*;
use crate::editor::data::{self, Data, Form, Sort, Spot};
use crate::*;

/// What the reader does in a pane showing a data file.
#[derive(Debug, Clone)]
pub enum DataMsg {
    /// Shown as a table, a tree, or the text it is.
    Show(Form),
    /// One of a workbook's sheets.
    Sheet(usize),
    /// The room the pane gives it, measured.
    Room(Size),
    /// A cell picked — or the cells to it, to `extend` what is picked.
    Pick {
        spot: Spot,
        extend: bool,
    },
    PickRow {
        row: usize,
        extend: bool,
    },
    PickAll,
    /// The rows put in the order of a column, the other way round, or back.
    Sort(usize),
    /// A column made this wide.
    Width {
        column: usize,
        width: f32,
    },
    /// A column made as wide as what is in it.
    Fit(usize),
    /// A row of a tree pressed: picked, and opened or closed. `deep`: with
    /// all that is in it.
    Node {
        id: Id,
        deep: bool,
    },
    /// Everything of a tree opened, or closed.
    OpenAll(bool),
    /// A right-click: on what, and where in the window.
    Menu {
        of: MenuOf,
        x: f32,
        y: f32,
    },
    MenuClosed,
    Act(DataAct),
    /// A card of a diagram picked — or, pressed again, what it is of gone
    /// to.
    Card(Option<usize>),
    OpenCard {
        card: usize,
        field: Option<usize>,
    },
    /// The whole of a diagram in view.
    FitDiagram,
    /// A value that is kept hidden shown, or hidden again; and every one.
    Reveal(Spot),
    RevealAll(bool),
}

/// What a right-click in a data file was on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuOf {
    Cell(Spot),
    Column(usize),
    Node(Id),
}

/// The menu a right-click opened.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DataMenu {
    pub pane: usize,
    pub of: MenuOf,
    pub x: f32,
    pub y: f32,
}

/// What a row of that menu does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataAct {
    Copy,
    CopyPath,
    SelectRow,
    SelectColumn,
    SelectAll,
    Reveal,
    /// The rows from the column's least, or its most — or as they are in
    /// the file.
    Sort(Option<bool>),
    OpenWithin(bool),
}

impl App {
    /// Read `v`'s text as data, where it is some, to be shown as the reader
    /// last had a file of its kind shown.
    pub(crate) fn read_data(&self, v: &mut Viewer) {
        v.read_data(false);
        self.take_form(v);
    }

    /// Have the files in the panes that are to be read as data, and take a
    /// while to be, read away from the window.
    pub(crate) fn read_data_apart(&mut self) -> Task<Message> {
        use crate::editor::viewer::Reading;
        let mut tasks = Vec::new();
        for v in self.proj.panes.iter_mut().flatten() {
            let Reading::Wanted { again } = v.reading else {
                continue;
            };
            v.reading = Reading::Begun { again };
            let (abs, source) = (v.abs.clone(), v.source.clone());
            tasks.push(Task::perform(
                async move {
                    let (path, text) = (abs.clone(), source.clone());
                    let read = move || Data::of_text(&path, &text).map(Box::new);
                    let data = tokio::task::spawn_blocking(read).await.ok().flatten();
                    (abs, source, data)
                },
                |(abs, source, data)| Message::Editor(EditorMsg::TextRead { abs, source, data }),
            ));
        }
        Task::batch(tasks)
    }

    /// What `source`, the text of `abs`, holds, read: shown in every pane
    /// that waits for it — one just opened, at the line it was opened at.
    pub(crate) fn on_text_read(
        &mut self,
        abs: &Path,
        source: &Arc<String>,
        data: Option<Box<Data>>,
    ) -> Task<Message> {
        use crate::editor::viewer::Reading;
        let mut opened = Vec::new();
        for pane in 0..self.proj.panes.len() {
            let Some(mut v) = self.proj.panes[pane].take() else {
                continue;
            };
            if v.abs == abs
                && Arc::ptr_eq(&v.source, source)
                && let Reading::Begun { again } = v.reading
            {
                v.take_data(data.as_deref().cloned(), again);
                if !again {
                    self.take_form(&mut v);
                    opened.push((pane, v.target_line, v.scroll_y));
                }
            }
            self.proj.panes[pane] = Some(v);
        }
        self.fit_data();
        Task::batch(
            opened
                .into_iter()
                .map(|(pane, target, y)| self.opened_at(pane, target, y)),
        )
    }

    pub(crate) fn take_form(&self, v: &mut Viewer) {
        let Some(data) = &mut v.data else {
            return;
        };
        match self.data_forms.get(&data.origin) {
            Some(Form::Source) => v.show_source = v.media.is_none(),
            // A script of one table is a script: the diagram asked for of
            // another says nothing of it.
            _ if data.text_first => v.show_source = v.media.is_none(),
            Some(&form) if data.has(form) => data.form = form,
            _ => {}
        }
    }

    /// The data file the reader is in, while it is what is on screen.
    pub(crate) fn data_mut(&mut self) -> Option<&mut Data> {
        ui::data_on_screen(self)?;
        self.active_viewer_mut()?.data.as_mut()
    }

    /// How wide a character of the code's face is, at the size it is read.
    pub(crate) fn data_char_w(&self) -> f32 {
        codeview::char_width(self.font_size)
    }

    pub(crate) fn on_data(&mut self, pane: usize, msg: DataMsg) -> Task<Message> {
        if !matches!(msg, DataMsg::Room(_)) {
            if pane == 0 || self.proj.split {
                self.proj.active = pane;
            }
            // The keys go on from what was pressed.
            self.code_focused = true;
        }
        let Some(v) = self.proj.panes.get_mut(pane).and_then(Option::as_mut) else {
            return Task::none();
        };
        let Some(data) = v.data.as_mut() else {
            return Task::none();
        };
        match msg {
            DataMsg::Show(form) => return self.show_data_as(pane, form),
            DataMsg::Sheet(sheet) => {
                let (x, y) = data.show(data.form, sheet, (v.scroll_x, v.scroll_y));
                return self.data_scrolled_to(pane, x, y);
            }
            DataMsg::Room(room) => {
                data.room = Some(room);
                self.fit_data();
                // Opened before it had a size to be put in view by.
                let unseen = self.proj.panes[pane]
                    .as_mut()
                    .is_some_and(|v| std::mem::take(&mut v.data_unseen));
                return match unseen {
                    true => self.data_in_view(pane, true),
                    false => Task::none(),
                };
            }
            DataMsg::Pick { spot, extend } => {
                self.selecting = true;
                if let Some(sheet) = data.table_mut() {
                    sheet.pick_at(spot, extend);
                }
            }
            DataMsg::PickRow { row, extend } => {
                self.selecting = true;
                if let Some(sheet) = data.table_mut() {
                    sheet.pick_row(row, extend);
                }
            }
            DataMsg::PickAll => {
                if let Some(sheet) = data.table_mut() {
                    sheet.pick_all();
                }
            }
            DataMsg::Sort(column) => data.sort(column),
            DataMsg::Width { column, width } => {
                let char_w = codeview::char_width(self.font_size);
                if let Some(sheet) = data.table_mut() {
                    sheet.set_column_w(column, width, char_w);
                }
            }
            DataMsg::Fit(column) => {
                if let Some(sheet) = data.table_mut() {
                    sheet.fit_column(column);
                }
            }
            DataMsg::Node { id, deep } => {
                if let Some(tree) = data.tree_mut() {
                    tree.pick = Some(id);
                    let depth = tree.row_of(id).map_or(0, |row| tree.rows[row].depth);
                    if tree.opens(id, depth) {
                        tree.toggle(id, deep);
                    }
                }
            }
            DataMsg::OpenAll(open) => {
                // The row at the top of the view stays there, where it is
                // still one.
                if let Some(tree) = data.tree_mut() {
                    let picked = tree.pick;
                    tree.set_all(open);
                    if picked.is_none() {
                        return self.data_scrolled_to(pane, 0.0, 0.0);
                    }
                }
                return self.data_in_view(pane, false);
            }
            DataMsg::Menu { of, x, y } => {
                match of {
                    // Outside what is picked, it is of the cell itself.
                    MenuOf::Cell(spot) => {
                        if let Some(sheet) = data.table_mut()
                            && !sheet.pick.is_some_and(|pick| pick.holds(spot))
                        {
                            sheet.pick_at(spot, false);
                        }
                    }
                    MenuOf::Node(id) => {
                        if let Some(tree) = data.tree_mut() {
                            tree.pick = Some(id);
                        }
                    }
                    MenuOf::Column(_) => {}
                }
                self.proj.data_menu = Some(DataMenu { pane, of, x, y });
            }
            DataMsg::MenuClosed => self.proj.data_menu = None,
            DataMsg::Act(act) => return self.on_data_act(act),
            DataMsg::Card(card) => {
                if let Some(chart) = data.chart_mut() {
                    chart.pick = card;
                }
            }
            DataMsg::OpenCard { card, field } => return self.open_card(pane, card, field),
            DataMsg::FitDiagram => {
                if let Some(chart) = data.chart_mut() {
                    chart.fitted += 1;
                }
            }
            DataMsg::Reveal(spot) => {
                if let Some(sheet) = data.table_mut() {
                    sheet.toggle_hidden(spot);
                }
            }
            DataMsg::RevealAll(shown) => {
                if let Some(sheet) = data.table_mut() {
                    sheet.show_hidden(shown);
                }
            }
        }
        self.data_caret(pane)
    }

    /// The file's caret is where the reader is in its data: Back and the
    /// trail return to it, its text opens at it, and the margin is of it.
    fn data_caret(&mut self, pane: usize) -> Task<Message> {
        let Some(v) = self.proj.panes.get_mut(pane).and_then(Option::as_mut) else {
            return Task::none();
        };
        if let Some(line) = v.shows_data().and_then(Data::line)
            && v.media.is_none()
        {
            v.caret = Some((line, 0));
            v.target_line = None;
            self.reader_moved_caret(pane);
        }
        self.follow_caret(Task::none())
    }

    /// Show `pane`'s file as `form`: at what was read in the view it
    /// leaves. Files of its kind are shown so from now on.
    fn show_data_as(&mut self, pane: usize, form: Form) -> Task<Message> {
        let Some(v) = self.proj.panes.get_mut(pane).and_then(Option::as_mut) else {
            return Task::none();
        };
        let Some(data) = v.data.as_ref() else {
            return Task::none();
        };
        let can = match form {
            Form::Source => v.media.is_none(),
            form => data.has(form),
        };
        if can {
            self.data_forms.insert(data.origin, form);
        }
        self.turn_data_to(pane, form)
    }

    /// What card `card` of `pane`'s diagram is of — its `field`, where that
    /// was pressed — gone to: a table's rows, or a line of the file, in its
    /// tree or its text.
    fn open_card(&mut self, pane: usize, card: usize, field: Option<usize>) -> Task<Message> {
        let Some(v) = self.proj.panes.get_mut(pane).and_then(Option::as_mut) else {
            return Task::none();
        };
        let Some(data) = v.data.as_mut() else {
            return Task::none();
        };
        if let Some(chart) = data.chart_mut() {
            chart.pick = Some(card);
        }
        match data.place_of(card, field) {
            Some(data::CardPlace::Cell { sheet, row }) => {
                let (x, y) = data.show(Form::Table, sheet, (v.scroll_x, v.scroll_y));
                (v.scroll_x, v.scroll_y) = (x, y);
                let spot = data.table_mut().and_then(|sheet| sheet.go_to_row(row));
                match spot {
                    Some(_) => self.data_in_view(pane, true),
                    None => self.data_scrolled_to(pane, x, y),
                }
            }
            Some(data::CardPlace::Line(line)) => {
                let form = match data.has(Form::Tree) {
                    true => Form::Tree,
                    false if v.media.is_none() => Form::Source,
                    // A script too long to be read as text.
                    false => {
                        if let Some(chart) = data.chart_mut() {
                            chart.pick = None;
                        }
                        return Task::none();
                    }
                };
                let turned = self.turn_data_to(pane, form);
                let gone = match form {
                    Form::Tree => {
                        if let Some(v) = self.proj.panes[pane].as_mut()
                            && let Some(data) = v.data.as_mut()
                        {
                            data.go_to_line(line);
                        }
                        self.fit_data();
                        let follow = self.data_caret(pane);
                        Task::batch([follow, self.data_in_view(pane, true)])
                    }
                    _ => {
                        let line_height = self.line_height();
                        if let Some(v) = self.proj.panes[pane].as_mut() {
                            v.caret = Some((line, 0));
                            v.scroll_y = v.scroll_offset_for(Some(line + 1), line_height);
                        }
                        let scrolled = self.restore_code_scroll(pane);
                        self.follow_caret(scrolled)
                    }
                };
                Task::batch([turned, gone])
            }
            // Read nowhere on — a database's view: put down again.
            None => {
                if let Some(chart) = data.chart_mut() {
                    chart.pick = None;
                }
                Task::none()
            }
        }
    }

    /// Turn `pane`'s file to `form`, at what was read in the view it leaves.
    fn turn_data_to(&mut self, pane: usize, form: Form) -> Task<Message> {
        let Some(v) = self.proj.panes.get_mut(pane).and_then(Option::as_mut) else {
            return Task::none();
        };
        let Some(data) = v.data.as_mut() else {
            return Task::none();
        };
        if form == Form::Source {
            if v.media.is_some() || v.show_source {
                return Task::none();
            }
            let line = data.line();
            data.show(form, data.sheet, (v.scroll_x, v.scroll_y));
            v.show_source = true;
            v.scroll_x = 0.0;
            v.scroll_y = 0.0;
            let line_height = self.line_height();
            let Some(v) = self.proj.panes[pane].as_mut() else {
                return Task::none();
            };
            if let Some(line) = line {
                v.caret = Some((line, 0));
                v.scroll_y = v.scroll_offset_for(Some(line + 1), line_height);
            }
            return self.restore_code_scroll(pane);
        }
        if !data.has(form) {
            return Task::none();
        }
        // From its text, at the caret's line; from its other view, at what
        // was picked there.
        let from = match v.show_source {
            true => v.caret.map(|(line, _)| line),
            false if data.form == form => return Task::none(),
            false => data.line(),
        };
        let scroll = match v.show_source {
            true => (0.0, 0.0),
            false => (v.scroll_x, v.scroll_y),
        };
        v.show_source = false;
        let (x, y) = data.show(form, data.sheet, scroll);
        (v.scroll_x, v.scroll_y) = (x, y);
        let found = from.and_then(|line| data.go_to_line(line));
        self.fit_data();
        let shown = match found {
            Some(_) => self.data_in_view(pane, true),
            None => self.data_scrolled_to(pane, x, y),
        };
        Task::batch([shown, self.draw_mermaid()])
    }

    /// Scroll `pane`'s data to `x`, `y`.
    fn data_scrolled_to(&mut self, pane: usize, x: f32, y: f32) -> Task<Message> {
        let Some(v) = self.proj.panes.get_mut(pane).and_then(Option::as_mut) else {
            return Task::none();
        };
        (v.scroll_x, v.scroll_y) = (x, y);
        operation::scroll_to(ui::code_scroll_id(pane), AbsoluteOffset { x, y })
    }

    /// Have what is picked in `pane` in view: scrolled no further than it
    /// takes — or, gone to from elsewhere, with rows over it too.
    pub(crate) fn data_in_view(&mut self, pane: usize, from_afar: bool) -> Task<Message> {
        let row_h = self.line_height();
        let char_w = self.data_char_w();
        let foot = ui::pill_over_code(self, pane);
        let Some(v) = self.proj.panes.get_mut(pane).and_then(Option::as_mut) else {
            return Task::none();
        };
        let Some(data) = v.shows_data().filter(|data| data.chart().is_none()) else {
            return Task::none();
        };
        let was = (v.scroll_x, v.scroll_y);
        let Some(to) = data.in_view(was, row_h, char_w, foot, from_afar) else {
            // No size yet: once it has one.
            v.data_unseen = data.room.is_none();
            return Task::none();
        };
        // Told even where it stays: a view built anew starts at the top.
        if to == was && !from_afar {
            return Task::none();
        }
        self.data_scrolled_to(pane, to.0, to.1)
    }

    /// Every tree set out in the room it has, at the size code is read.
    pub(crate) fn fit_data(&mut self) {
        let char_w = self.data_char_w();
        for v in self.proj.panes.iter_mut().flatten() {
            if let Some(data) = v.data.as_mut() {
                data.fit(char_w);
            }
        }
    }

    /// A data file opened in `pane` at `target` (from 1), or at its top.
    pub(crate) fn data_opened(&mut self, pane: usize, target: Option<usize>) -> Task<Message> {
        let Some(v) = self.proj.panes.get_mut(pane).and_then(Option::as_mut) else {
            return Task::none();
        };
        if v.shows_data().is_none() {
            return Task::none();
        }
        v.target_line = None;
        let found = target.and_then(|line| v.data.as_mut()?.go_to_line(line.saturating_sub(1)));
        self.fit_data();
        if target.is_none()
            && let Some(end) = self.log_end(pane)
        {
            return self.data_scrolled_to(pane, 0.0, end);
        }
        let shown = match found {
            Some(_) => {
                let Some(v) = self.proj.panes[pane].as_mut() else {
                    return Task::none();
                };
                (v.scroll_x, v.scroll_y) = (0.0, 0.0);
                // The trail says the line gone to, not the last one read.
                if v.media.is_none() {
                    let at = v.shows_data().and_then(Data::line);
                    v.caret = at.map(|line| (line, 0)).or(v.caret);
                }
                self.data_in_view(pane, true)
            }
            None => self.data_scrolled_to(pane, 0.0, 0.0),
        };
        Task::batch([shown, self.draw_mermaid()])
    }

    /// Where `pane` is scrolled to for the last line of the log it shows to
    /// be in view: `None` of anything else, and of a log its reader put in
    /// an order of their own. What a program said last is what its log is
    /// opened for.
    fn log_end(&self, pane: usize) -> Option<f32> {
        let v = self.proj.panes.get(pane)?.as_ref()?;
        let data = v.shows_data()?;
        let sheet = data.table().filter(|sheet| sheet.sorted.is_none())?;
        if data.origin != data::Origin::Log {
            return None;
        }
        // Past the end: the view stops at it, however much it shows.
        Some(sheet.rows() as f32 * self.line_height())
    }

    /// The panes that show the end of `abs`, a log: what is written to it
    /// next is to come into view.
    pub(crate) fn logs_followed(&self, abs: &Path) -> Vec<usize> {
        let at_end = |&pane: &usize| -> bool {
            let Some(v) = self.proj.panes[pane].as_ref().filter(|v| v.abs == abs) else {
                return false;
            };
            let room = v.data.as_ref().and_then(|data| data.room);
            let shown = room.map_or(0.0, |room| room.height);
            self.log_end(pane)
                .is_some_and(|end| v.scroll_y + shown >= end)
        };
        (0..self.proj.panes.len()).filter(at_end).collect()
    }

    /// The panes of `follow` are at the end of the logs they show again.
    pub(crate) fn follow_logs(&mut self, follow: &[usize]) -> Task<Message> {
        Task::batch(follow.iter().map(|&pane| match self.log_end(pane) {
            Some(end) => self.data_scrolled_to(pane, 0.0, end),
            None => Task::none(),
        }))
    }

    // -- what is found ---------------------------------------------------------

    /// What the find bar's query finds in the data on screen, and whether
    /// the query, a pattern, is none.
    pub(crate) fn data_matches(&self, data: &Data) -> (Vec<find::Match>, bool) {
        let find = &self.proj.find;
        let matcher = PreviewMatcher::of_search(&SearchOptions {
            query: find.query.clone(),
            case_sensitive: find.case_sensitive,
            whole_word: find.whole_word,
            regex: find.regex,
            ..SearchOptions::default()
        });
        match matcher {
            Some(matcher) => (data.find(&matcher), false),
            None => (Vec::new(), find.regex && !find.query.trim().is_empty()),
        }
    }

    /// Go to the match `at` of the data on screen.
    pub(crate) fn data_go_to_match(&mut self, at: find::Match) -> Task<Message> {
        let pane = self.proj.active;
        let Some(data) = self.data_mut() else {
            return Task::none();
        };
        let (first, second, _) = at;
        if let Some(sheet) = data.table_mut() {
            // A column's name is over its first cell.
            sheet.pick_at((first.saturating_sub(1), second), false);
        } else if let Some(tree) = data.tree_mut() {
            tree.go_to(first as Id);
        } else if let Some(chart) = data.chart_mut() {
            chart.go_to(first);
        }
        let follow = self.data_caret(pane);
        Task::batch([follow, self.data_in_view(pane, true)])
    }

    // -- the keys --------------------------------------------------------------

    /// A key pressed with the data on screen and the keys its own: `None`
    /// for one it has no use for.
    pub(crate) fn data_key(
        &mut self,
        key: &keyboard::Key,
        modifiers: keyboard::Modifiers,
    ) -> Option<Task<Message>> {
        use keyboard::Key;
        use keyboard::key::Named;
        let pane = self.proj.active;
        let row_h = self.line_height();
        let foot = ui::pill_over_code(self, pane);
        let data = self.data_mut()?;
        if let Some(picked) = data.chart().map(|chart| chart.pick) {
            return self.chart_key(pane, picked, key, modifiers);
        }
        let page = data.page(row_h, foot) as i64;
        const FAR: i64 = i64::MAX / 4;
        let cmd = modifiers.command();
        let extend = modifiers.shift();
        let (rows, columns) = match key.as_ref() {
            Key::Named(Named::ArrowDown) if cmd => (FAR, 0),
            Key::Named(Named::ArrowUp) if cmd => (-FAR, 0),
            Key::Named(Named::ArrowRight) if cmd => (0, FAR),
            Key::Named(Named::ArrowLeft) if cmd => (0, -FAR),
            Key::Named(Named::Home) if cmd => (-FAR, -FAR),
            Key::Named(Named::End) if cmd => (FAR, FAR),
            _ if cmd || modifiers.alt() => return None,
            Key::Named(Named::ArrowDown) | Key::Character("j" | "J") => (1, 0),
            Key::Named(Named::ArrowUp) | Key::Character("k" | "K") => (-1, 0),
            Key::Named(Named::ArrowRight) | Key::Character("l" | "L") => (0, 1),
            Key::Named(Named::ArrowLeft) | Key::Character("h" | "H") => (0, -1),
            Key::Named(Named::PageDown) => (page, 0),
            Key::Named(Named::PageUp) => (-page, 0),
            Key::Named(Named::Space) if data.table().is_some() => {
                (if extend { -page } else { page }, 0)
            }
            Key::Named(Named::Home) | Key::Character("0" | "^") => (0, -FAR),
            Key::Named(Named::End) | Key::Character("$") => (0, FAR),
            Key::Character("g") => (-FAR, 0),
            Key::Character("G") => (FAR, 0),
            Key::Named(Named::Enter) if data.table().is_some() => {
                let spot = data.table()?.pick?.head;
                return Some(self.on_data(pane, DataMsg::Reveal(spot)));
            }
            Key::Named(Named::Enter | Named::Space) => {
                let id = data.tree()?.pick?;
                return Some(self.on_data(pane, DataMsg::Node { id, deep: extend }));
            }
            Key::Character("/") => return Some(self.find_in_data()),
            Key::Character("n") if self.proj.find.open => {
                return Some(self.update(Message::Editor(EditorMsg::FindStep(1))));
            }
            Key::Character("N") if self.proj.find.open => {
                return Some(self.update(Message::Editor(EditorMsg::FindStep(-1))));
            }
            Key::Character("y") => return Some(self.copy_data()),
            _ => return None,
        };
        // `G` and the capitals take Shift to type: only an arrow, or a page,
        // brings the pick on with it.
        let extend = extend && matches!(key, Key::Named(named) if *named != Named::Space);
        if let Some(sheet) = data.table_mut() {
            sheet.step(rows, columns, extend);
        } else if let Some(tree) = data.tree_mut() {
            match columns {
                1 => tree.step_in(),
                -1 => tree.step_out(),
                // A row of it has no ends: Home and End are the file's.
                far if rows == 0 => {
                    tree.step(far);
                }
                _ => {
                    tree.step(rows);
                }
            }
        }
        let follow = self.data_caret(pane);
        Some(Task::batch([follow, self.data_in_view(pane, false)]))
    }

    /// A key pressed with a diagram on screen: an arrow picks the card that
    /// way, Enter goes to what it is of.
    fn chart_key(
        &mut self,
        pane: usize,
        picked: Option<usize>,
        key: &keyboard::Key,
        modifiers: keyboard::Modifiers,
    ) -> Option<Task<Message>> {
        use keyboard::Key;
        use keyboard::key::Named;
        if modifiers.command() || modifiers.alt() {
            return None;
        }
        let way = match key.as_ref() {
            Key::Named(Named::ArrowDown) | Key::Character("j") => (0.0, 1.0),
            Key::Named(Named::ArrowUp) | Key::Character("k") => (0.0, -1.0),
            Key::Named(Named::ArrowRight) | Key::Character("l") => (1.0, 0.0),
            Key::Named(Named::ArrowLeft) | Key::Character("h") => (-1.0, 0.0),
            Key::Named(Named::Enter | Named::Space) => {
                let open = DataMsg::OpenCard {
                    card: picked?,
                    field: None,
                };
                return Some(self.on_data(pane, open));
            }
            Key::Character("/") => return Some(self.find_in_data()),
            Key::Character("n") if self.proj.find.open => {
                return Some(self.update(Message::Editor(EditorMsg::FindStep(1))));
            }
            Key::Character("N") if self.proj.find.open => {
                return Some(self.update(Message::Editor(EditorMsg::FindStep(-1))));
            }
            Key::Character("y") => return Some(self.copy_data()),
            _ => return None,
        };
        let chart = self.data_mut()?.chart_mut()?;
        let map = chart.cards()?.clone();
        if let Some(card) = ui::card_beside(&map, picked, way) {
            chart.go_to(card);
        }
        Some(self.data_caret(pane))
    }

    /// `/`: the find bar, what is typed looked for from what is picked on.
    fn find_in_data(&mut self) -> Task<Message> {
        let from = self
            .data_mut()
            .map(|data| match (data.table(), data.tree()) {
                (Some(sheet), _) => sheet
                    .pick
                    .map_or((0, 0), |pick| (pick.head.0 + 1, pick.head.1)),
                (_, Some(tree)) => (tree.pick.unwrap_or_default() as usize, 0),
                _ => (data.chart().and_then(|chart| chart.pick).unwrap_or(0), 0),
            });
        self.proj.find.from_caret = from;
        self.on_find_opened()
    }

    /// Esc: what is picked comes down to one cell, and a card is put down.
    /// Whether there was more.
    pub(crate) fn data_let_go(&mut self) -> bool {
        if let Some(chart) = self.data_mut().and_then(Data::chart_mut) {
            return chart.pick.take().is_some();
        }
        let Some(sheet) = self.data_mut().and_then(Data::table_mut) else {
            return false;
        };
        match sheet.pick {
            Some(pick) if !pick.is_one() => {
                sheet.pick = Some(data::Pick::at(pick.anchor));
                true
            }
            _ => false,
        }
    }

    // -- its menu --------------------------------------------------------------

    /// Copy what is picked: cells as a spreadsheet takes them, a value as
    /// it reads.
    pub(crate) fn copy_data(&mut self) -> Task<Message> {
        let Some(data) = self.data_mut() else {
            return Task::none();
        };
        let (text, cells) = if let Some(sheet) = data.table() {
            let Some(pick) = sheet.pick else {
                return Task::none();
            };
            let (rows, columns) = pick.area();
            (sheet.copied(), rows.len() * columns.len())
        } else if let Some(chart) = data.chart() {
            let picked = chart.cards().zip(chart.pick);
            let card = picked.and_then(|(map, card)| map.nodes.get(card));
            (card.map(|card| card.label.clone()), 1)
        } else {
            let picked = data.tree().and_then(|tree| Some((tree, tree.pick?)));
            (picked.map(|(tree, id)| tree.json.copied(id)), 1)
        };
        let Some(text) = text else {
            return Task::none();
        };
        self.status = match cells {
            1 => tr!("Copied").to_string(),
            _ => tr!("Copied {n} cells", n = ui::thousands(cells)),
        };
        iced::clipboard::write(text)
    }

    fn on_data_act(&mut self, act: DataAct) -> Task<Message> {
        let Some(menu) = self.proj.data_menu.take() else {
            return Task::none();
        };
        let pane = menu.pane;
        let Some(data) = self.data_mut() else {
            return Task::none();
        };
        match act {
            DataAct::Copy => {
                if let MenuOf::Column(column) = menu.of {
                    let name = data.table().map(|sheet| sheet.name(column).into_owned());
                    self.status = tr!("Copied").to_string();
                    return name.map_or_else(Task::none, iced::clipboard::write);
                }
                return self.copy_data();
            }
            DataAct::CopyPath => {
                let MenuOf::Node(id) = menu.of else {
                    return Task::none();
                };
                let path = data.tree().map(|tree| tree.json.path(id));
                self.status = tr!("Copied").to_string();
                return path.map_or_else(Task::none, iced::clipboard::write);
            }
            DataAct::SelectRow | DataAct::SelectColumn | DataAct::SelectAll => {
                if let Some(sheet) = data.table_mut() {
                    match (act, menu.of) {
                        (DataAct::SelectRow, MenuOf::Cell((row, _))) => sheet.pick_row(row, false),
                        (
                            DataAct::SelectColumn,
                            MenuOf::Cell((_, column)) | MenuOf::Column(column),
                        ) => sheet.pick_column(column),
                        _ => sheet.pick_all(),
                    }
                }
            }
            DataAct::Reveal => {
                if let (MenuOf::Cell(spot), Some(sheet)) = (menu.of, data.table_mut()) {
                    sheet.toggle_hidden(spot);
                }
            }
            DataAct::Sort(down) => {
                if let MenuOf::Column(column) = menu.of {
                    data.sort_by(down.map(|down| Sort { column, down }));
                }
            }
            DataAct::OpenWithin(open) => {
                if let (MenuOf::Node(id), Some(tree)) = (menu.of, data.tree_mut()) {
                    tree.set_open(id, open, true);
                }
            }
        }
        self.data_caret(pane)
    }
}
