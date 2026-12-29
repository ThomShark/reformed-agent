// SPDX-License-Identifier: MIT
// See LICENSE and NOTICE for copyright notices and Reformed Agent attribution.

// ---------------------------------------------------------------------------
// Message box: what happens to its text besides typing
// ---------------------------------------------------------------------------

use super::backtrack::BACKTRACK_EDIT_CANCELLED;
use super::*;

/// How many edits can be undone.
pub(super) const UNDO_LIMIT: usize = 200;

/// Whether `key` undoes an edit (`false`) or redoes one (`true`).
fn undo_or_redo(key: &KeyEvent) -> Option<bool> {
    let shift = key.modifiers.contains(KeyModifiers::SHIFT);
    match (key.code, key.modifiers & !KeyModifiers::SHIFT) {
        (KeyCode::Char('z' | 'Z'), KeyModifiers::CONTROL) => Some(shift),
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
        self.selection_anchor = None;
        self.refresh_completions_for_app(Some(app));
        true
    }
}
