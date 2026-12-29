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

/// Joins typed characters that were read together into 1 text. Nobody types them this fast, so
/// they are a paste on 1 line.
pub(super) fn join_typed(events: impl Iterator<Item = TerminalEvent>) -> Vec<TerminalEvent> {
    let typed = |event: &TerminalEvent| match event {
        TerminalEvent::Key(key) => typed_char(key),
        _ => None,
    };
    let mut joined: Vec<TerminalEvent> = Vec::new();
    for event in events {
        if let (Some(ch), Some(last)) = (typed(&event), joined.last_mut()) {
            if let TerminalEvent::Typed(text) = last {
                text.push(ch);
                continue;
            }
            if let Some(first) = typed(last) {
                *last = TerminalEvent::Typed(String::from_iter([first, ch]));
                continue;
            }
        }
        joined.push(event);
    }
    joined
}

/// A command's name and the text after it.
fn split_command(text: &str) -> (&str, &str) {
    let text = text.trim();
    let (name, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    (name, rest.trim_start())
}

/// The text to open in the editor when `input` is `/prompt` or an alias of it. A quick command of
/// that name goes first.
pub(super) fn editor_draft(app: &App, input: &str) -> Option<String> {
    if !commands::is_slash_command(input, Some(&app.config)) {
        return None;
    }
    let quick_commands = &app.config.quick_commands;
    let command = match quick_commands.get(&commands::quick_command_key(input)) {
        Some(quick) if quick.kind.trim().eq_ignore_ascii_case("alias") => {
            format!("{} {}", quick.target.as_deref()?, split_command(input).1)
        }
        Some(_) => return None,
        None => input.to_string(),
    };
    let (name, text) = split_command(&command);
    (hermes_cli_ui::canonical_command(name) == "/prompt").then(|| text.to_string())
}

/// The columns for text in a message box of `box_width`: without the 2 borders and a column for a
/// cursor after the last character.
pub(super) fn input_text_width(box_width: u16) -> usize {
    usize::from(box_width).saturating_sub(3).max(1)
}

/// The columns of `ch` on the screen. A control character shows as a space.
fn char_width(ch: char) -> usize {
    ch.width().unwrap_or(1)
}

/// The byte ranges of `input` that the message box shows as rows. A line that is too long breaks
/// before the word that passes `width`, or inside a word that is itself too long. A space may hang
/// past the end of a full row.
pub(super) fn input_rows(input: &str, width: usize) -> Vec<std::ops::Range<usize>> {
    let mut rows = Vec::new();
    let mut row = 0;
    let mut columns = 0;
    // The start of the current word and the columns before it in the row.
    let mut word = (0, 0);
    for (at, ch) in input.char_indices() {
        let end = at + ch.len_utf8();
        if ch == '\n' {
            rows.push(row..at);
            row = end;
            columns = 0;
            word = (row, 0);
            continue;
        }
        let size = char_width(ch);
        let hangs = ch == ' ' && columns == width;
        if columns > 0 && columns + size > width && !hangs {
            let (cut, used) = if columns - word.1 + size <= width {
                word
            } else {
                (at, columns)
            };
            rows.push(row..cut);
            row = cut;
            columns -= used;
            word = (row, 0);
        }
        columns += size;
        if ch.is_whitespace() {
            word = (end, columns);
        }
    }
    rows.push(row..input.len());
    rows
}

impl TuiState {
    /// The rows of the message box, `width` columns wide.
    pub(super) fn input_line_text(&self, width: usize) -> Vec<Line<'static>> {
        input_rows(&self.input, width)
            .into_iter()
            .map(|row| Line::from(self.input[row].replace(char::is_control, " ")))
            .collect()
    }

    /// The row and column of the cursor in the message box.
    pub(super) fn input_cursor(&self, width: usize) -> (usize, usize) {
        let cursor = Self::clamp_char_boundary(&self.input, self.cursor_position);
        let rows = input_rows(&self.input, width);
        let row = rows
            .iter()
            .rposition(|row| row.start <= cursor)
            .unwrap_or(0);
        let before = &self.input[rows[row].start..cursor];
        (row, before.chars().map(char_width).sum())
    }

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

    /// Adds text whose keys came together, read at `read_at`. In a picker it can only filter, as a
    /// pasted `d` or digit must not act on an entry.
    pub(super) fn type_text(&mut self, text: &str, app: &mut App, read_at: Instant) {
        if let Some(modal) = self.modal.as_mut() {
            if !matches!(modal.kind, PickerKind::InteractiveQuestion { .. }) {
                modal.query.push_str(text);
                modal.refresh_filter();
            }
        } else if self.history_search_active {
            for ch in text.chars() {
                self.handle_key(KeyEvent::from(KeyCode::Char(ch)), app);
            }
        } else {
            self.insert_paste_at_cursor(text);
            self.refresh_completions_for_app(Some(app));
            return;
        }
        // The Enter at the end of a paste must not choose what it found.
        self.approvals.composer_filled(read_at);
    }

    /// The message to send after the editor closes, empty when there is none. A command waits in
    /// the box for Enter, and a failure keeps `input`, which opened the editor.
    pub(super) fn edited_prompt(
        &mut self,
        app: &App,
        input: &str,
        edited: Result<Option<String>, AgentError>,
    ) -> String {
        let (kept, notice) = match edited {
            Ok(Some(text)) if !commands::is_slash_command(&text, Some(&app.config)) => return text,
            Ok(Some(text)) => (Some(text), "Press Enter to run this command".to_string()),
            Ok(None) => (None, "Empty prompt; nothing sent.".to_string()),
            Err(err) => (
                Some(input.to_string()),
                format!("Could not open prompt editor: {err}"),
            ),
        };
        if let Some(kept) = kept {
            self.put_before_message(kept);
            self.approvals.composer_filled(Instant::now());
        }
        self.status_message = notice;
        String::new()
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
