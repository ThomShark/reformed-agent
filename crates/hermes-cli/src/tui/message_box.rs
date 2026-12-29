// SPDX-License-Identifier: MIT
// See LICENSE and NOTICE for copyright notices and Reformed Agent attribution.

// ---------------------------------------------------------------------------
// Message box: what happens to its text besides typing
// ---------------------------------------------------------------------------

use super::backtrack::BACKTRACK_EDIT_CANCELLED;
use super::*;

/// How many edits can be undone.
pub(super) const UNDO_LIMIT: usize = 200;

pub(super) const CLEAR_HINT: &str = "esc again to clear the message";
pub(super) const CLEARED_NOTICE: &str = "Message cleared. Ctrl+Z brings it back.";

/// What the box showed before Up or a command put other text in it.
pub(super) struct SetAside {
    unsent: String,
    /// The sent prompt that Up shows instead. Once edited, it is unsent text too.
    recalled: String,
}

/// Whether `key` undoes an edit (`false`) or redoes one (`true`).
fn undo_or_redo(key: &KeyEvent) -> Option<bool> {
    let shift = key.modifiers.contains(KeyModifiers::SHIFT);
    match (key.code, key.modifiers & !KeyModifiers::SHIFT) {
        (KeyCode::Char('z' | 'Z'), KeyModifiers::CONTROL | KeyModifiers::SUPER) => Some(shift),
        (KeyCode::Char('y' | 'Y'), KeyModifiers::CONTROL) => Some(true),
        _ => None,
    }
}

impl TuiState {
    /// Keeps the text and cursor that an edit replaced, so that an undo brings them back.
    pub(super) fn remember_edit(&mut self, before: (String, usize)) {
        if before.0 == self.input {
            return;
        }
        self.redo.clear();
        self.undo.push(before);
        let excess = self.undo.len().saturating_sub(UNDO_LIMIT);
        self.undo.drain(..excess);
    }

    /// Undoes or redoes the last edit if `key` asks for it. Returns whether it does.
    pub(super) fn handle_undo_key(&mut self, key: &KeyEvent, app: &mut App) -> bool {
        let (from, to) = match undo_or_redo(key) {
            Some(false) => (&mut self.undo, &mut self.redo),
            Some(true) => (&mut self.redo, &mut self.undo),
            None => return false,
        };
        let Some((input, cursor)) = from.pop() else {
            return true;
        };
        to.push((
            std::mem::replace(&mut self.input, input),
            std::mem::replace(&mut self.cursor_position, cursor),
        ));
        // Text from before the picked prompt must not rewind the conversation.
        if self.input.is_empty() && self.backtrack_edit.take().is_some() {
            self.status_message = BACKTRACK_EDIT_CANCELLED.to_string();
        }
        // The unsent text is back, so Up starts from the newest prompt again.
        let aside = self.set_aside.as_ref();
        if aside.is_some_and(|aside| aside.unsent == self.input) {
            self.set_aside = None;
        }
        self.selection_anchor = None;
        self.refresh_completions_for_app(Some(app));
        true
    }

    /// Shows `text` in the box. No completions open, as they would take the next Up or Down.
    pub(super) fn recall(&mut self, text: String) {
        self.cursor_position = text.len();
        self.input = text;
        self.selection_anchor = None;
        self.completions.clear();
        self.completion_index = None;
    }

    /// As `recall`, and an undo brings back what `text` replaced.
    pub(super) fn replace_message(&mut self, text: String) {
        let before = (self.input.clone(), self.cursor_position);
        self.recall(text);
        self.remember_edit(before);
    }

    /// As `replace_message`, and unsent text in the box returns with Down or after the next send.
    pub(super) fn put_before_message(&mut self, text: String) {
        if self.set_aside.is_none() && !self.input.trim().is_empty() {
            self.set_aside = Some(SetAside {
                unsent: self.input.clone(),
                recalled: String::new(),
            });
        }
        self.replace_message(text);
    }

    /// Up on the first line: shows the prompt before this one and sets unsent text aside.
    pub(super) fn show_older_prompt(&mut self, app: &mut App) {
        if self.set_aside.is_none() {
            app.history_index = app.input_history.len();
        }
        let Some(recalled) = app.history_prev().map(str::to_string) else {
            return;
        };
        self.recall_prompt(recalled);
    }

    /// Down on the last line: shows the prompt after this one. After the newest prompt comes the
    /// unsent text.
    pub(super) fn show_newer_prompt(&mut self, app: &mut App) {
        if self.set_aside.is_none() {
            return;
        }
        if let Some(recalled) = app.history_next().map(str::to_string) {
            self.recall_prompt(recalled);
        } else if let Some(aside) = self.set_aside.take() {
            self.recall(aside.unsent);
        }
    }

    fn recall_prompt(&mut self, recalled: String) {
        let unsent = match self.set_aside.take() {
            Some(aside) => aside.unsent,
            None => self.input.clone(),
        };
        self.recall(recalled.clone());
        self.set_aside = Some(SetAside { unsent, recalled });
    }

    /// Takes the message to send. Unsent text that was set aside goes back in the box, where a
    /// second Enter must not send it.
    pub(super) fn take_message(&mut self, app: &mut App) -> String {
        app.history_index = app.input_history.len();
        let message = self.input.clone();
        let aside = self.set_aside.take();
        self.replace_message(aside.map(|aside| aside.unsent).unwrap_or_default());
        if !self.input.is_empty() {
            self.approvals.composer_filled(Instant::now());
        }
        message
    }

    /// The texts of the box that are not sent yet: the one set aside, then the one that shows.
    pub(super) fn unsent_box_texts(&self) -> impl Iterator<Item = &String> {
        let aside = self
            .set_aside
            .as_ref()
            .filter(|aside| !aside.unsent.trim().is_empty());
        let shown = Some(&self.input).filter(|text| {
            !text.trim().is_empty() && aside.is_none_or(|aside| aside.recalled != **text)
        });
        aside.map(|aside| &aside.unsent).into_iter().chain(shown)
    }

    /// Esc with text in the box. One press keeps the text, and the next in a row clears it.
    pub(super) fn clear_with_esc(&mut self) {
        self.backtrack_unprime();
        self.clear_primed = !self.clear_primed;
        let notice = if self.clear_primed {
            CLEAR_HINT
        } else {
            self.recall(String::new());
            CLEARED_NOTICE
        };
        self.status_message = notice.to_string();
    }

    /// Another key or a paste comes between 2 presses of Esc.
    pub(super) fn unprime_esc(&mut self) {
        self.backtrack_unprime();
        if std::mem::take(&mut self.clear_primed) && self.status_message == CLEAR_HINT {
            self.status_message.clear();
        }
    }
}
