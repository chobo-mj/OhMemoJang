use super::*;

impl Document {
    // Editor, IME and image state is keyed by the old tab indices in each
    // viewport. Retire those keys in every view, including the main preview.
    pub(super) fn editor_id(&self, id: Id) -> Id {
        if self.tab_generation == 0 {
            id
        } else {
            id.with(("tabs", self.tab_generation))
        }
    }

    pub(crate) fn prepare_tabs(&mut self, body: &mut String, now: f64) {
        self.leave_cells(now);
        if let Some(tab) = self.tabs.first_mut() {
            if self.first_tab_changed {
                body.clone_from(&tab.body);
                self.first_tab_changed = false;
            } else if tab.body != *body {
                transform_spans(&tab.body, body, &mut tab.spans, &Format::default(), NOWHERE);
                tab.body.clone_from(body);
            }
        }
    }

    pub(crate) fn finish_tabs(&mut self, body: &mut String, active: usize) {
        body.clone_from(&self.tabs[0].body);
        self.first_tab_changed = false;
        self.select_after_transfer(active);
    }

    pub(super) fn select_after_transfer(&mut self, active: usize) {
        self.active = active.min(self.tabs.len() - 1);
        if self.tabs[self.active].hidden {
            self.active = self
                .tabs
                .iter()
                .position(|t| !t.hidden)
                .unwrap_or(self.active);
            self.tabs[self.active].hidden = false;
        }
        self.tab_scroll = self.tabs[..self.active]
            .iter()
            .filter(|t| !t.hidden)
            .count();
        self.tab_generation = self.tab_generation.wrapping_add(1);
        self.rename = None;
        self.requested_selection = None;
        self.requested_tab = None;
        self.from_title = None;
        self.used_in = None;
        self.selection = 0..0;
        self.format = Format::default();
        self.last_caret = 0;
        self.editing = false;
        self.ime = false;
        self.ime_begun = false;
        self.ime_opens = false;
        self.keep_cells = false;
        self.keys_in_cells = false;
        self.cell_to_show = None;
        self.leave_picture();
        self.found = Found::default();
        self.undo = UndoStack::default();
        self.undo_cursor = None;
        self.undo_focus = false;
    }

    pub(crate) fn import_tabs(&mut self, slot: usize, mut tabs: Vec<Tab>) {
        for t in &mut tabs {
            // A tab id is local to a note, including its tab trash.
            t.id = self.allocate_tab_id();
        }
        self.tabs.splice(slot..slot, tabs);
    }

    pub(crate) fn scroll_tabs(&mut self, forward: bool) {
        if forward {
            self.tab_scroll = self.tab_scroll.saturating_add(1);
        } else {
            self.tab_scroll = self.tab_scroll.saturating_sub(1);
        }
    }
}

impl Tab {
    pub(crate) fn prepend_title(&mut self, title: &str) {
        if title.trim().is_empty() {
            return;
        }
        if self.title == "본문" || self.title.trim().is_empty() {
            self.title = title.to_owned();
        }
        if self.body.lines().next() == Some(title) {
            return;
        }
        let prefix = format!("{title}\n");
        let shift = prefix.chars().count();
        self.body.insert_str(0, &prefix);
        for span in &mut self.spans {
            span.range = span.range.start + shift..span.range.end + shift;
        }
    }
}
