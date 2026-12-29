// SPDX-License-Identifier: MIT
// See LICENSE and NOTICE for copyright notices and Reformed Agent attribution.

use super::message_box::{
    editor_draft, input_rows, CLEARED_NOTICE, CLEAR_HINT, UNDO_BYTES, UNDO_LIMIT,
};

const NO_KEY: KeyModifiers = KeyModifiers::NONE;
const CTRL: KeyModifiers = KeyModifiers::CONTROL;
const ALT: KeyModifiers = KeyModifiers::ALT;
const CMD: KeyModifiers = KeyModifiers::SUPER;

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
        (KeyCode::Backspace, CMD, "one\ntwo x", 9, "one\n", 4),
        (KeyCode::Backspace, CMD, "one\ntwo", 4, "onetwo", 3),
        (KeyCode::Delete, CMD, "one two\nx", 1, "o\nx", 1),
        (KeyCode::Delete, CMD, "one\ntwo", 3, "onetwo", 3),
        (KeyCode::Left, CMD, "one two", 7, "one two", 0),
        (KeyCode::Right, CMD, "one two", 0, "one two", 7),
        (KeyCode::Char('v'), CMD, "one", 3, "one", 3),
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
        ((KeyCode::Char('z'), CMD), ""),
        ((KeyCode::Char('z'), CMD | KeyModifiers::SHIFT), "z"),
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

    // So are those that take too much space, but never the last one.
    let mut state = TuiState::default();
    state.insert_paste_at_cursor(&"a".repeat(UNDO_BYTES / 2));
    for _ in 0..4 {
        state.insert_paste_at_cursor("b");
    }
    assert_eq!(state.undo.len(), 1);
    state.insert_paste_at_cursor(&"a".repeat(UNDO_BYTES));
    let whole = state.input.clone();
    box_press(&mut state, &mut app, KeyCode::Esc, NO_KEY);
    box_press(&mut state, &mut app, KeyCode::Esc, NO_KEY);
    assert!(state.input.is_empty() && state.undo.len() == 1);
    box_press(&mut state, &mut app, undo.0, undo.1);
    assert!(state.input == whole);
}

/// What the interface gets when a Windows console reports `text` as keys without a pause.
fn console_events(text: &str) -> Vec<TerminalEvent> {
    let mut keys = text.chars().map(|ch| {
        let code = match ch {
            '\r' => KeyCode::Enter,
            ch => KeyCode::Char(ch),
        };
        CrosstermEvent::Key(KeyEvent::from(code))
    });
    let (sender, mut events) = mpsc::unbounded_channel();
    let open = std::sync::atomic::AtomicBool::new(false);
    let gap = Some(PASTED_KEY_GAP);
    assert!(forward_terminal_events(&open, |_| keys.next(), gap, &sender));
    std::iter::from_fn(|| events.try_recv().ok().map(|(event, _)| event)).collect()
}

#[test]
fn a_line_pasted_as_keys_only_filters_a_picker() {
    if !crate::isolated_test_profile::enter(
        "tui::tests::a_line_pasted_as_keys_only_filters_a_picker",
    ) {
        return;
    }
    let mut app = app_after(&["old prompt"]);
    let mut state = TuiState::default();
    let now = Instant::now();
    let mut paste = |state: &mut TuiState, line: &str| {
        let events = console_events(&format!("{line}\r"));
        let [TerminalEvent::Typed(text), TerminalEvent::Key(enter)] = events.as_slice() else {
            panic!("a line and Enter");
        };
        assert_eq!((text.as_str(), enter.code), (line, KeyCode::Enter));
        state.add_text(TerminalEvent::Typed(text.clone()), &mut app, now);
        key_passes(state, KeyCode::Enter, now)
    };
    let picker = |kind| {
        let items = ["deepseek", "2nd"].map(|label| PickerItem {
            label: label.to_string(),
            detail: String::new(),
            value: label.to_string(),
        });
        PickerModal::new(kind, "Pick", items.to_vec())
    };

    // On its own, `d` disconnects a provider and a digit chooses an entry.
    state.open_modal(picker(PickerKind::ModelProvider));
    assert!(!paste(&mut state, "deep"));
    let modal = state.modal.as_ref().unwrap();
    assert_eq!(modal.query, "deep");
    assert_eq!(modal.selected_item().unwrap().value, "deepseek");
    let prompt = "Which?".to_string();
    state.open_modal(picker(PickerKind::InteractiveQuestion { prompt }));
    assert!(!paste(&mut state, "22"));
    let modal = state.modal.as_ref().unwrap();
    assert!(modal.query.is_empty() && modal.selected_filtered == 0);
    state.close_modal();

    // A search takes it too. Otherwise it goes in the box as 1 edit, and Enter sends it.
    state.history_search_active = true;
    assert!(!paste(&mut state, "old"));
    assert_eq!(state.history_search_query, "old");
    assert_eq!(state.input, "old prompt");
    state = TuiState::default();
    assert!(paste(&mut state, "/mode"));
    assert_eq!(state.input, "/mode");
    assert_eq!(state.undo.len(), 1);
    assert!(state.completions.contains(&"/model".to_string()));

    // A paste that was read before a prompt returned to the box does not shorten the rest.
    state = TuiState::default();
    let later = now + Duration::from_millis(400);
    state.approvals.composer_filled(later);
    state.history_search_active = true;
    state.add_text(TerminalEvent::Typed("old".to_string()), &mut app, now);
    let soon = now + Duration::from_millis(600);
    assert!(!key_passes(&mut state, KeyCode::Enter, soon));

    // A picker ignores a paste of any other kind.
    state = TuiState::default();
    state.open_modal(picker(PickerKind::ModelProvider));
    let lines = TerminalEvent::Paste("one\ntwo".to_string());
    state.add_text(lines, &mut app, now);
    assert_eq!(state.status_message, "Paste ignored while picker is open");
    assert!(state.input.is_empty());

    // Keys that come after an Enter are joined as well. A key on its own stays a key.
    let keys = ['\r', 'a', 'b'].map(|ch| match ch {
        '\r' => TerminalEvent::Key(KeyEvent::from(KeyCode::Enter)),
        ch => TerminalEvent::Key(KeyEvent::from(KeyCode::Char(ch))),
    });
    let joined = message_box::join_typed(keys.into_iter());
    assert!(matches!(joined.as_slice(),
        [TerminalEvent::Key(_), TerminalEvent::Typed(text)] if text == "ab"));
    let single = console_events("d");
    assert!(matches!(single.as_slice(), [TerminalEvent::Key(_)]));
}

#[test]
fn long_lines_break_between_words_and_inside_long_ones() {
    for (input, width, expected) in [
        ("", 5, vec![""]),
        ("hello", 5, vec!["hello"]),
        ("hello world", 5, vec!["hello ", "world"]),
        ("hello  world", 5, vec!["hello ", " ", "world"]),
        ("hello\tworld", 5, vec!["hello", "\t", "world"]),
        ("a bcdef", 4, vec!["a ", "bcde", "f"]),
        ("a bcd界", 4, vec!["a ", "bcd", "界"]),
        ("a bc界", 4, vec!["a ", "bc界"]),
        ("ab\n\ncde", 2, vec!["ab", "", "cd", "e"]),
        ("a b\nabc d", 4, vec!["a b", "abc ", "d"]),
        ("e\u{301}e\u{301}e", 2, vec!["e\u{301}e\u{301}", "e"]),
        ("界a", 1, vec!["界", "a"]),
        ("ab\r\nc", 3, vec!["ab\r", "c"]),
        ("❤\u{fe0f}❤\u{fe0f}x", 4, vec!["❤\u{fe0f}❤\u{fe0f}", "x"]),
        ("❤\u{fe0f}❤\u{fe0f}", 3, vec!["❤\u{fe0f}", "❤\u{fe0f}"]),
        ("👩\u{200d}💻ab", 4, vec!["👩\u{200d}💻ab"]),
    ] {
        let rows: Vec<_> = input_rows(input, width)
            .into_iter()
            .map(|row| &input[row])
            .collect();
        assert_eq!(rows, expected, "{input:?} at {width}");
    }
}

#[test]
fn the_cursor_is_where_the_screen_draws_it() {
    // The Arabic letters join, but the screen gives each its own column, as it does for a
    // half-width sound mark.
    for (input, expected) in [
        ("a\tb", (0, 3)),
        ("❤\u{fe0f}❤\u{fe0f}", (0, 4)),
        ("❤\u{fe0f}❤\u{fe0f}❤\u{fe0f}", (1, 2)),
        ("\u{644}\u{627}", (0, 2)),
        ("\u{ff76}\u{ff9e}abc", (1, 1)),
        ("ab\n", (1, 0)),
    ] {
        assert_eq!(box_with(input, input.len()).input_cursor(4), expected, "{input:?}");
    }

    // No part of a long row of emoji is cut off.
    let state = box_with(&"❤\u{fe0f}".repeat(40), 0);
    let rendered = rendered_frame(80, 4, |frame, colors| {
        render_input(frame, &state, Rect::new(0, 0, 80, 4), colors);
    });
    assert_eq!(rendered.matches('❤').count(), 40, "{rendered:?}");
}

#[test]
fn the_cursor_follows_the_text_in_a_wrapped_message() {
    let area = Rect::new(0, 0, 8, 4);
    let mut state = box_with("hello world\tagain", 0);
    // Each row holds 5 columns, and 2 of the 4 rows fit.
    for (cursor, x, y, shown, hidden) in [
        (0, 1, 1, "hello", "again"),
        (5, 6, 1, "hello", "again"),
        (6, 1, 2, "world", "again"),
        (11, 1, 2, "world", "hello"),
        (12, 1, 2, "again", "hello"),
        (13, 2, 2, "again", "hello"),
        (17, 6, 2, "again", "hello"),
    ] {
        state.cursor_position = cursor;
        let mut position = None;
        let rendered = rendered_frame(area.width, area.height, |frame, colors| {
            position = render_input(frame, &state, area, colors);
        });
        assert_eq!(position, Some(Position { x, y }), "cursor {cursor}");
        assert!(rendered.contains(shown), "cursor {cursor}: {rendered:?}");
        assert!(!rendered.contains(hidden), "cursor {cursor}: {rendered:?}");
    }
}

#[test]
fn the_message_box_grows_with_wrapped_lines_up_to_10_rows() {
    if !crate::isolated_test_profile::enter(
        "tui::tests::the_message_box_grows_with_wrapped_lines_up_to_10_rows",
    ) {
        return;
    }
    let app = app_after(&[]);
    for (input, top) in [
        (String::new(), 20),
        ("a".repeat(27), 20),
        ("a".repeat(28), 19),
        ("a\n".repeat(9), 11),
        ("a\n".repeat(30), 11),
    ] {
        let mut state = box_with(&input, input.len());
        let backend = ratatui::backend::TestBackend::new(30, 24);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| render(frame, &app, &mut state, &Theme::default_theme()))
            .unwrap();
        let cells = terminal.backend().buffer().content();
        let box_top = cells.chunks(30).position(|row| {
            let row: String = row.iter().map(|cell| cell.symbol()).collect();
            row.contains(" Message ")
        });
        assert_eq!(box_top, Some(top), "{input:?}");
    }
}

/// An app whose user sent `prompts` before.
fn app_after(prompts: &[&str]) -> App {
    let mut app = build_test_app(&hermes_config::hermes_home());
    app.input_history = prompts.iter().map(|prompt| prompt.to_string()).collect();
    app
}

#[test]
fn one_esc_or_up_never_loses_the_unsent_text() {
    if !crate::isolated_test_profile::enter("tui::tests::one_esc_or_up_never_loses_the_unsent_text")
    {
        return;
    }
    let mut app = app_after(&["old", "/\nb"]);
    let mut state = TuiState::default();
    let mut press =
        |state: &mut TuiState, code, modifiers| box_press(state, &mut app, code, modifiers);

    state.insert_paste_at_cursor("one\ntwo");
    let draft = at_end("one\ntwo");
    // Inside the text Up and Down move by line. At its edges they browse.
    assert_eq!(press(&mut state, KeyCode::Down, NO_KEY), draft);
    assert_eq!(press(&mut state, KeyCode::Up, NO_KEY).1, 3);
    assert_eq!(press(&mut state, KeyCode::Down, NO_KEY).1, 7);
    press(&mut state, KeyCode::Up, NO_KEY);
    assert_eq!(press(&mut state, KeyCode::Up, NO_KEY), at_end("/\nb"));
    assert!(state.completions.is_empty());
    press(&mut state, KeyCode::Up, NO_KEY);
    assert_eq!(press(&mut state, KeyCode::Up, NO_KEY), at_end("old"));
    assert_eq!(press(&mut state, KeyCode::Up, NO_KEY), at_end("old"));
    assert_eq!(press(&mut state, KeyCode::Down, NO_KEY), at_end("/\nb"));
    assert_eq!(press(&mut state, KeyCode::Down, NO_KEY), draft);
    assert_eq!(press(&mut state, KeyCode::Down, NO_KEY), draft);

    // Esc keeps the text until a second Esc in a row, and Ctrl+Z restores it.
    assert_eq!(press(&mut state, KeyCode::Esc, NO_KEY), draft);
    assert_eq!(state.status_message, CLEAR_HINT);
    press(&mut state, KeyCode::Left, NO_KEY);
    assert!(state.status_message.is_empty());
    press(&mut state, KeyCode::Right, NO_KEY);
    press(&mut state, KeyCode::Esc, NO_KEY);
    state.insert_paste_at_cursor("!");
    let longer = at_end("one\ntwo!");
    assert_eq!(press(&mut state, KeyCode::Esc, NO_KEY), longer);
    assert_eq!(press(&mut state, KeyCode::Esc, NO_KEY), at_end(""));
    assert_eq!(state.status_message, CLEARED_NOTICE);
    assert_eq!(press(&mut state, KeyCode::Char('z'), CTRL), longer);
}

#[test]
fn sending_an_earlier_prompt_gives_the_unsent_text_back() {
    if !crate::isolated_test_profile::enter(
        "tui::tests::sending_an_earlier_prompt_gives_the_unsent_text_back",
    ) {
        return;
    }
    let mut app = app_after(&["older", "old"]);
    let mut state = TuiState::default();
    state.insert_paste_at_cursor("half");
    let up = box_press(&mut state, &mut app, KeyCode::Up, NO_KEY);
    assert_eq!(up, at_end("old"));
    assert_eq!(state.take_message(&mut app), "old");
    assert_eq!(app.history_index, 2);
    assert_eq!((state.input.as_str(), state.cursor_position), ("half", 4));
    // A second press of the same Enter does not send it.
    assert!(!key_passes(&mut state, KeyCode::Enter, Instant::now()));

    // Without unsent text the box is empty. An undo finds what was in it.
    assert_eq!(state.take_message(&mut app), "half");
    assert!(state.input.is_empty());
    let undone = box_press(&mut state, &mut app, KeyCode::Char('z'), CTRL);
    assert_eq!(undone, at_end("half"));

    // Once undo brings the unsent text back, nothing else is set aside.
    for (code, modifiers, expected) in [
        (KeyCode::Up, NO_KEY, "old"),
        (KeyCode::Up, NO_KEY, "older"),
        (KeyCode::Char('z'), CTRL, "old"),
        (KeyCode::Char('z'), CTRL, "half"),
        (KeyCode::Up, NO_KEY, "old"),
        (KeyCode::Down, NO_KEY, "half"),
    ] {
        let after = box_press(&mut state, &mut app, code, modifiers);
        assert_eq!(after, at_end(expected));
    }
    assert_eq!(state.take_message(&mut app), "half");
    assert!(state.input.is_empty());

    // Without earlier prompts, Up sets nothing aside.
    app.input_history.clear();
    state.insert_paste_at_cursor("hello");
    box_press(&mut state, &mut app, KeyCode::Up, NO_KEY);
    assert_eq!(state.take_message(&mut app), "hello");
    assert!(state.input.is_empty());
}

/// Presses `keys` as the interface does and gives the messages that were sent. A command runs.
/// `^` holds Ctrl for the next key, and `↑ ↓ ← ⎋ ⏎` are the keys they show.
async fn press_keys(app: &mut App, state: &mut TuiState, keys: &str) -> Vec<String> {
    let mut sent = Vec::new();
    let mut keys = keys.chars();
    while let Some(ch) = keys.next() {
        let key = match ch {
            '^' => KeyEvent::new(KeyCode::Char(keys.next().unwrap()), CTRL),
            '↑' => KeyEvent::from(KeyCode::Up),
            '↓' => KeyEvent::from(KeyCode::Down),
            '←' => KeyEvent::from(KeyCode::Left),
            '⎋' => KeyEvent::from(KeyCode::Esc),
            '⏎' => KeyEvent::from(KeyCode::Enter),
            ch => KeyEvent::from(KeyCode::Char(ch)),
        };
        if state.modal_active() {
            let action = state.handle_modal_key(key);
            dispatch_modal_action(action, app, state).await.unwrap();
            continue;
        }
        assert!(!state.handle_key(key, app));
        if !is_submit_shortcut(&key, &state.input) {
            persist_typed_composer_draft(app, state);
            continue;
        }
        if !can_submit_input(app, state) {
            continue;
        }
        let message = state.take_message(app);
        let saved = persist_tui_composer_draft(app, state);
        if commands::is_slash_command(&message, Some(&app.config)) {
            let earlier = queued_messages::Conversation::of(app);
            let result = app.handle_input(&message).await;
            finish_slash_command(app, state, result, &earlier, saved, Instant::now());
        }
        sent.push(message);
    }
    state.draft_saver.save_typed();
    sent
}

#[tokio::test]
async fn text_that_a_sent_prompt_replaces_is_never_lost() {
    if !crate::isolated_test_profile::enter(
        "tui::tests::text_that_a_sent_prompt_replaces_is_never_lost",
    ) {
        return;
    }
    let (mut app, _server, _) = queue_app().await;
    for (keys, shown, sent, draft) in [
        // Up keeps text typed after an earlier prompt, and an edit of one.
        ("↑^ubrand new↑↓↓", "brand new", "", "brand new"),
        ("↑er↓", "older", "", "older"),
        ("half↑er↓", "half", "", "older\n\nhalf"),
        ("half↑er↓⏎", "older", "half", "older"),
        ("half↑er↑↓⏎", "older", "old", "half\n\nolder"),
        // An untouched prompt is not a draft.
        ("↑", "old", "", ""),
        ("↑↓", "", "", ""),
        // A search sets text aside too. Esc brings it back and keeps what was typed since.
        ("half^rol", "old", "", "half"),
        ("half^rol⏎", "half", "old", "half"),
        ("half^rol⏎⏎", "", "old half", ""),
        ("half^rol⎋", "half", "", "half"),
        ("half^rol^r", "old", "", "half"),
        ("half^rol^r↑↓↓", "half", "", "half"),
        ("↑↑^rol⎋↓", "old", "", ""),
        // Undo and redo keep what is set aside.
        ("half↑^z^y⏎", "half", "old", "half"),
        ("half↑⏎^z⏎", "half", "old old", "half"),
        ("half↑↑^z↓", "half", "", "half"),
    ] {
        app.input_history = ["older", "old"].map(String::from).to_vec();
        let mut state = TuiState::default();
        let messages = press_keys(&mut app, &mut state, keys).await;
        assert_eq!(state.input, shown, "{keys}");
        assert_eq!(messages.join(" "), sent, "{keys}");
        assert_eq!(queue_draft(&app).unwrap_or_default(), draft, "{keys}");
    }

    // The prompt that `/undo` restores is unsent, edited or not.
    for (edit, restored) in [("", "one"), ("!", "one!")] {
        app.messages = vec![Message::user("one")];
        app.input_history = vec!["/undo".to_string()];
        let mut state = TuiState::default();
        assert_eq!(press_keys(&mut app, &mut state, "half↑⏎").await, ["/undo"]);
        press_keys(&mut app, &mut state, &format!("{edit}↓")).await;
        assert_eq!(state.input, "half");
        assert_eq!(queue_draft(&app), Some(format!("{restored}\n\nhalf")));
        press_keys(&mut app, &mut state, "↓").await;
        assert_eq!(state.input, restored);
    }

    // The cursor returns as well.
    app.input_history = vec!["old".to_string()];
    let mut state = TuiState::default();
    press_keys(&mut app, &mut state, "half←^rol⎋").await;
    assert_eq!((state.input.as_str(), state.cursor_position), ("half", 3));
}

#[tokio::test]
async fn leaving_a_picked_prompt_ends_its_edit() {
    if !crate::isolated_test_profile::enter("tui::tests::leaving_a_picked_prompt_ends_its_edit") {
        return;
    }
    let (mut app, _server, _) = queue_app().await;
    app.input_history = vec!["old".to_string()];
    for (leave, sent, left) in [("↓", "half", None), ("↑", "old", Some("half"))] {
        let mut state = TuiState::default();
        press_keys(&mut app, &mut state, "half↑⎋⎋⎋⎋⏎").await;
        assert_eq!(state.input, "one");
        assert!(state.backtrack_edit.is_some());
        assert_eq!(queue_draft(&app).as_deref(), Some("half"));

        press_keys(&mut app, &mut state, leave).await;
        assert_eq!(state.status_message, super::backtrack::BACKTRACK_EDIT_CANCELLED);
        assert_eq!(press_keys(&mut app, &mut state, "⏎").await, [sent]);
        assert_eq!(app.messages.len(), 1);
        assert_eq!(queue_draft(&app).as_deref(), left);
    }

    // With nothing set aside, Down keeps the edit.
    let mut state = TuiState::default();
    press_keys(&mut app, &mut state, "⎋⎋⏎↓").await;
    assert_eq!(state.input, "one");
    assert!(state.backtrack_edit.is_some());
}

#[tokio::test]
async fn unsent_text_stays_in_the_session_it_was_typed_in() {
    if !crate::isolated_test_profile::enter(
        "tui::tests::unsent_text_stays_in_the_session_it_was_typed_in",
    ) {
        return;
    }
    let (mut app, _server, _) = queue_app().await;
    let first = app.session_id.clone();
    let draft_of = |app: &App, session: &str| {
        let root = app.state_root.clone();
        let draft = crate::app::ComposerDraft::new(root, session, String::new());
        draft.saved().unwrap().unwrap_or_default()
    };
    let mut state = TuiState::default();
    // `/resume` looks for this file.
    app.persist_session_snapshot(None).unwrap();
    app.input_history = vec!["/new".to_string()];
    press_keys(&mut app, &mut state, "half↑⏎").await;
    assert_eq!(state.input, "");
    let second = app.session_id.clone();
    assert_eq!([&first, &second].map(|id| draft_of(&app, id)), ["half", ""]);

    // The other session shows its own draft, or nothing once it has none.
    app.input_history = vec![format!("/resume {first}")];
    press_keys(&mut app, &mut state, "late↑⏎").await;
    assert_eq!((app.session_id.as_str(), state.input.as_str()), (first.as_str(), "half"));
    assert_eq!([&first, &second].map(|id| draft_of(&app, id)), ["half", "late"]);
    let root = app.state_root.clone();
    assert!(crate::app::ComposerDraft::new(root, &second, String::new()).save());
    app.input_history = vec![format!("/resume {second}")];
    press_keys(&mut app, &mut state, "↑⏎").await;
    assert_eq!((app.session_id.as_str(), state.input.as_str()), (second.as_str(), ""));
    assert_eq!([&first, &second].map(|id| draft_of(&app, id)), ["half", ""]);

    // A draft that only returns to the box is not saved again.
    let stamp = "2026-01-01T00:00:00Z";
    let drafts = serde_json::json!({"version": 1, "drafts": [
        {"session_id": first, "text": "PaperLanternDraft", "updated_at": stamp},
        {"session_id": "different-session", "text": "OtherDraft", "updated_at": stamp},
    ]});
    let store = app.state_root.join("composer-drafts.json");
    std::fs::write(&store, drafts.to_string()).unwrap();
    app.input_history = vec![format!("/resume {first}")];
    press_keys(&mut app, &mut state, "↑⏎").await;
    assert_eq!(state.input, "PaperLanternDraft");
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&store).unwrap()).unwrap();
    assert_eq!(saved, drafts);

    // Text that could not be saved stays in the box.
    std::fs::write(&store, "{").unwrap();
    app.input_history = vec!["/new".to_string()];
    let mut state = TuiState::default();
    press_keys(&mut app, &mut state, "half↑⏎").await;
    assert!(![first, second].contains(&app.session_id));
    assert_eq!(state.input, "half");
}

#[test]
fn sent_prompts_are_there_after_a_restart() {
    if !crate::isolated_test_profile::enter("tui::tests::sent_prompts_are_there_after_a_restart") {
        return;
    }
    let mut app = app_after(&[]);
    let path = app.state_root.join(crate::input_history::FILE_NAME);

    // Without the full screen, prompts are not saved.
    app.remember_input("scripted");
    assert!(!path.exists());
    let (sender, _events) = mpsc::unbounded_channel();
    app.set_stream_handle(Some(StreamHandle::from(sender)));
    for prompt in ["typed\nprompt", "typed\nprompt"] {
        app.remember_input(prompt);
        assert_eq!(app.input_history, ["scripted", "typed\nprompt"]);
    }

    app.input_history = vec!["this session".to_string()];
    app.load_input_history();
    assert_eq!(app.input_history, ["typed\nprompt", "this session"]);
    assert_eq!(app.history_index, 2);

    // A history that cannot be read or saved stops nothing.
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    app.load_input_history();
    app.remember_input("still sent");
    assert_eq!(app.input_history.last().unwrap(), "still sent");
    assert_eq!(app.history_index, 3);
}

#[test]
fn the_editor_opens_for_the_prompt_command_and_its_text_is_sent_or_kept() {
    if !crate::isolated_test_profile::enter(
        "tui::tests::the_editor_opens_for_the_prompt_command_and_its_text_is_sent_or_kept",
    ) {
        return;
    }
    let mut app = app_after(&[]);
    for (input, draft) in [
        ("/prompt", Some("")),
        (" /compose one\n  two", Some("one\n  two")),
        ("/help", None),
        ("prompt", None),
        ("", None),
    ] {
        assert_eq!(editor_draft(&app, input).as_deref(), draft, "{input:?}");
    }

    // Quick commands go first. An alias of /prompt opens the editor too.
    let mut config = (*app.config).clone();
    for (name, quick) in [
        ("prompt", serde_json::json!({"type": "exec", "command": "true"})),
        ("e", serde_json::json!({"type": "alias", "target": "/prompt Review"})),
        ("my_edit", serde_json::json!({"type": " Alias ", "target": " /compose "})),
        ("h", serde_json::json!({"type": "alias", "target": "/help"})),
        ("blank", serde_json::json!({"type": "alias", "target": " "})),
        ("none", serde_json::json!({"type": "alias"})),
    ] {
        let quick = serde_json::from_value(quick).unwrap();
        config.quick_commands.insert(name.to_string(), quick);
    }
    app.config = std::sync::Arc::new(config);
    for (input, draft) in [
        ("/prompt", None),
        ("/compose", Some("")),
        ("/E one\ntwo", Some("Review one\ntwo")),
        ("/my-edit", Some("")),
        ("/h", None),
        ("/blank", None),
        ("/none", None),
        ("e one", None),
    ] {
        assert_eq!(editor_draft(&app, input).as_deref(), draft, "{input:?}");
    }

    let text = |text: &str| Ok(Some(text.to_string()));
    let failed = Err(AgentError::Config("no editor".to_string()));
    for (edited, sent, shown, notice) in [
        (text("a\nb"), "a\nb", "unsent", ""),
        (text("/undo"), "", "/undo", "Press Enter to run"),
        (Ok(None), "", "unsent", "Empty prompt; nothing sent."),
        (failed, "", "/prompt x", "no editor"),
    ] {
        let mut state = box_with("unsent", 6);
        assert_eq!(state.edited_prompt(&app, "/prompt x", edited), sent);
        assert_eq!(state.input, shown);
        assert!(state.status_message.contains(notice));
        assert_eq!(state.status_message.is_empty(), notice.is_empty());
        // An Enter meant for the editor does not send what waits, and the unsent text returns.
        let passes = key_passes(&mut state, KeyCode::Enter, Instant::now());
        assert_eq!(passes, shown == "unsent");
        state.take_message(&mut app);
        assert_eq!(state.input == "unsent", shown != "unsent");
    }
}

#[test]
fn ctrl_c_in_the_editor_is_not_for_the_chat() {
    let closed = Instant::now();
    let earlier = closed.checked_sub(Duration::from_millis(1)).unwrap();
    assert!(was_for_editor(Some(closed), earlier));
    assert!(was_for_editor(Some(closed), closed + STOP_COOLDOWN / 2));
    assert!(!was_for_editor(Some(closed), closed + STOP_COOLDOWN));
    assert!(!was_for_editor(None, closed));
}

#[tokio::test]
async fn ctrl_c_held_in_the_editor_does_not_close_the_chat() {
    if !crate::isolated_test_profile::enter(
        "tui::tests::ctrl_c_held_in_the_editor_does_not_close_the_chat",
    ) {
        return;
    }
    let (mut app, _server, _) = queue_app().await;
    let mut state = TuiState::default();
    let (_events, mut lane) = mpsc::unbounded_channel();
    state.edited_prompt(&app, "/prompt", Ok(None));
    let closed = Instant::now();
    for (read_at, open) in [(closed, true), (closed + 2 * STOP_COOLDOWN, false)] {
        handle_ctrl_c(&mut app, &mut state, &mut None, &mut lane, read_at).await;
        assert_eq!(app.running, open);
    }
}

#[tokio::test]
async fn unsent_text_survives_a_queued_prompt_a_command_and_a_restart() {
    if !crate::isolated_test_profile::enter(
        "tui::tests::unsent_text_survives_a_queued_prompt_a_command_and_a_restart",
    ) {
        return;
    }
    let (mut app, _server, mut state) = queue_app().await;
    app.input_history = vec!["old".to_string()];
    state.insert_paste_at_cursor("half");
    box_press(&mut state, &mut app, KeyCode::Up, NO_KEY);

    // The draft holds the unsent text, and an earlier prompt only once it is edited.
    persist_tui_composer_draft(&app, &mut state);
    assert_eq!(queue_draft(&app).as_deref(), Some("half"));
    state.insert_paste_at_cursor("er");
    persist_tui_composer_draft(&app, &mut state);
    assert_eq!(queue_draft(&app).as_deref(), Some("half\n\nolder"));

    // A message that waits for a reply leaves the unsent text in the box.
    state.begin_processing_cycle("fixture");
    assert!(!can_submit_input(&mut app, &mut state));
    assert!(queue_shows(&state, "1 waiting: older"));
    assert_eq!(state.input, "half");

    // So does the prompt that `/undo` puts in the box, until it is sent.
    state.finish_processing_cycle("done");
    let earlier = queued_messages::Conversation::of(&app);
    app.messages = vec![Message::user("one")];
    app.undo_last();
    finish_slash_command(&mut app, &mut state, Ok(()), &earlier, true, Instant::now());
    assert_eq!(state.input, "one");
    let draft = queue_draft(&app).unwrap();
    assert!(draft.ends_with("half\n\none"), "{draft}");
    assert_eq!(state.take_message(&mut app), "one");
    assert_eq!(state.input, "half");
}
