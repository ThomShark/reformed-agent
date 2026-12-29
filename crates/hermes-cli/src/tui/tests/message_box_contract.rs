// SPDX-License-Identifier: MIT
// See LICENSE and NOTICE for copyright notices and Reformed Agent attribution.

use super::message_box::UNDO_LIMIT;

const NO_KEY: KeyModifiers = KeyModifiers::NONE;
const CTRL: KeyModifiers = KeyModifiers::CONTROL;
const ALT: KeyModifiers = KeyModifiers::ALT;

fn box_with(input: &str, cursor: usize) -> TuiState {
    TuiState {
        input: input.to_string(),
        cursor_position: cursor,
        ..TuiState::default()
    }
}

/// Presses a key and gives the text and cursor after it.
fn box_press(
    state: &mut TuiState,
    app: &mut App,
    code: KeyCode,
    modifiers: KeyModifiers,
) -> (String, usize) {
    assert!(!state.handle_key(KeyEvent::new(code, modifiers), app));
    (state.input.clone(), state.cursor_position)
}

/// `text` with the cursor behind it.
fn at_end(text: &str) -> (String, usize) {
    (text.to_string(), text.len())
}

#[test]
fn editing_keys_move_and_delete_by_word_and_line() {
    let alt_gr = CTRL | ALT;
    for (code, modifiers, input, cursor, expected, moved) in [
        (KeyCode::Backspace, NO_KEY, "one two", 7, "one tw", 6),
        (KeyCode::Backspace, CTRL, "one two", 7, "one ", 4),
        (KeyCode::Backspace, ALT, "one two", 7, "one ", 4),
        (KeyCode::Char('w'), CTRL, "one two  x", 9, "one x", 4),
        (KeyCode::Char('w'), CTRL, "one", 0, "one", 0),
        (KeyCode::Char('w'), ALT, "one", 3, "one", 3),
        (KeyCode::Delete, NO_KEY, "one two", 0, "ne two", 0),
        (KeyCode::Delete, CTRL, "one two", 0, " two", 0),
        (KeyCode::Delete, ALT, "one two", 3, "one", 3),
        (KeyCode::Char('d'), ALT, "a b", 0, " b", 0),
        (KeyCode::Char('d'), ALT, "a b", 3, "a b", 3),
        (KeyCode::Char('u'), CTRL, "one\ntwo", 5, "one\nwo", 4),
        (KeyCode::Char('u'), CTRL, "one\ntwo", 4, "onetwo", 3),
        (KeyCode::Char('u'), ALT, "one", 3, "one", 3),
        (KeyCode::Char('k'), CTRL, "one\ntwo", 1, "o\ntwo", 1),
        (KeyCode::Char('k'), CTRL, "one\ntwo", 3, "onetwo", 3),
        (KeyCode::Char('k'), alt_gr, "one", 0, "one", 0),
        (KeyCode::Char('b'), ALT, "one two", 7, "one two", 4),
        (KeyCode::Char('b'), CTRL, "one two", 7, "one two", 7),
        (KeyCode::Left, ALT, "one two", 7, "one two", 4),
        (KeyCode::Char('f'), ALT, "one two", 0, "one two", 3),
        (KeyCode::Right, ALT, "a bc", 0, "a bc", 1),
        (KeyCode::Char('e'), CTRL, "one two", 3, "one two", 7),
    ] {
        let mut state = box_with(input, cursor);
        state.apply_editor_input(KeyEvent::new(code, modifiers));
        assert_eq!(
            (state.input.as_str(), state.cursor_position),
            (expected, moved),
            "{modifiers:?} {code:?} in {input:?}"
        );
    }
}

#[test]
fn undo_and_redo_step_through_the_edits_of_a_message() {
    if !crate::isolated_test_profile::enter(
        "tui::tests::undo_and_redo_step_through_the_edits_of_a_message",
    ) {
        return;
    }
    let mut app = build_test_app(&hermes_config::hermes_home());
    let mut state = TuiState::default();
    let undo = (KeyCode::Char('z'), CTRL);
    let redo = (KeyCode::Char('y'), CTRL);
    let shift_redo = (KeyCode::Char('Z'), CTRL | KeyModifiers::SHIFT);
    for ((code, modifiers), expected) in [
        (undo, ""),
        ((KeyCode::Char('z'), NO_KEY), "z"),
        ((KeyCode::Char('y'), NO_KEY), "zy"),
        (undo, "z"),
        (redo, "zy"),
        (redo, "zy"),
        (undo, "z"),
        (undo, ""),
        (shift_redo, "z"),
        // A new edit drops what was undone.
        ((KeyCode::Char('x'), NO_KEY), "zx"),
        (redo, "zx"),
        ((KeyCode::Char('w'), CTRL), ""),
        (undo, "zx"),
    ] {
        let after = box_press(&mut state, &mut app, code, modifiers);
        assert_eq!(after, at_end(expected), "{modifiers:?} {code:?}");
    }
    state.insert_paste_at_cursor("one\ntwo");
    let undone = box_press(&mut state, &mut app, undo.0, undo.1);
    assert_eq!(undone, at_end("zx"));

    // Moving the cursor is not an edit, and the oldest edits are dropped.
    let edits = state.undo.len();
    box_press(&mut state, &mut app, KeyCode::Left, NO_KEY);
    assert_eq!(state.undo.len(), edits);
    for _ in 0..UNDO_LIMIT {
        state.insert_paste_at_cursor("a");
    }
    assert_eq!(state.undo.len(), UNDO_LIMIT);
    assert_eq!(state.undo[0].0, "zx");
}
