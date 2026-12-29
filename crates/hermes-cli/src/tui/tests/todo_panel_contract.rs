// SPDX-License-Identifier: MIT
// See LICENSE and NOTICE for copyright notices and Reformed Agent attribution.

use serde_json::json;

use super::*;
use crate::tui::tests::build_test_app;

fn started(todos: &mut TodoList, args: Value) {
    todos.on_event(&json!({"ui_event": "tool_start", "todo": args}));
}

fn finished(todos: &mut TodoList, result: Value) {
    todos.on_event(&json!({"ui_event": "tool_complete", "todo": result}));
}

/// A list of `(title, status)`, whose IDs are their places.
fn list(items: &[(&str, &str)]) -> TodoList {
    let mut todos = TodoList::default();
    let items = items.iter().enumerate();
    let items = items.map(
        |(id, (title, status))| json!({"id": id.to_string(), "title": title, "status": status}),
    );
    finished(&mut todos, json!({"todos": items.collect::<Vec<_>>()}));
    todos
}

#[test]
fn the_list_follows_the_calls_of_the_tool() {
    let mut todos = TodoList::default();
    assert!(todos.lines(true, 9).is_empty());
    assert!(todos.lines(false, 9).is_empty());
    for (id, title) in [
        ("a", "Rake\nleaves"),
        ("b", "\u{1b}[31mWater\u{1b}[0m  pots"),
        ("c", "Rest"),
        ("d", " \u{200b}\n"),
    ] {
        finished(
            &mut todos,
            json!({"status": "ok", "id": id, "title": title}),
        );
    }
    assert_eq!(
        todos.lines(true, 9),
        [
            " ▾ To-do (0/3)",
            "   [ ] Rake leaves",
            "   [ ] Water pots",
            "   [ ] Rest"
        ]
    );

    // 2 updates run at once and finish in the other order. The third does not finish.
    started(
        &mut todos,
        json!({"action": "update", "id": "a", "status": "completed"}),
    );
    started(
        &mut todos,
        json!({"action": "update", "id": "b", "status": "in_progress"}),
    );
    started(
        &mut todos,
        json!({"action": "update", "id": "c", "title": "Never"}),
    );
    started(&mut todos, json!({"action": "list", "id": "c"}));
    assert_eq!(todos.updates.len(), 3);
    for id in ["b", "a", "unknown"] {
        finished(
            &mut todos,
            json!({"status": "ok", "id": id, "action": "updated"}),
        );
    }
    // A failed call, and an update of an item that the list has not shown.
    finished(&mut todos, Value::Null);
    finished(&mut todos, json!({"status": "completed", "id": "untitled"}));
    assert_eq!(
        todos.lines(true, 9),
        [
            " ▾ To-do (1/3)",
            "   [x] Rake leaves",
            "   [>] Water pots",
            "   [ ] Rest"
        ]
    );
    assert_eq!(todos.lines(false, 9), [" ▸ To-do (1/3) · 2 still pending"]);

    todos.turn_started();
    assert!(todos.updates.is_empty());
    finished(
        &mut todos,
        json!({"todos": [
            {"id": "b", "title": "Water all pots", "status": "completed"},
            {"id": "c", "title": "", "status": "cancelled"},
            {"id": "e", "title": "Sweep", "status": "pending"},
        ]}),
    );
    assert_eq!(
        todos.lines(true, 9),
        [
            " ▾ To-do (3/4)",
            "   [x] Rake leaves",
            "   [x] Water all pots",
            "   [-] Rest",
            "   [ ] Sweep"
        ]
    );
}

#[test]
fn an_update_that_succeeds_after_a_failed_one_is_shown() {
    let mut todos = list(&[("Rake", "pending")]);
    started(
        &mut todos,
        json!({"action": "update", "id": "0", "status": "in_progress"}),
    );
    finished(&mut todos, Value::Null);
    started(
        &mut todos,
        json!({"action": "update", "id": "0", "status": "completed"}),
    );
    finished(
        &mut todos,
        json!({"status": "ok", "id": "0", "action": "updated"}),
    );
    assert_eq!(todos.lines(false, 9), [" ▸ To-do (1/1)"]);
    assert!(todos.updates.is_empty());
}

#[test]
fn a_finished_list_goes_with_the_next_turn_and_an_open_one_stays() {
    let mut open = list(&[("Rake", "completed"), ("Rest", "pending")]);
    let mut closed = list(&[("Rake", "completed"), ("Rest", "cancelled")]);
    for todos in [&mut open, &mut closed] {
        todos.turn_started();
    }
    assert_eq!(open.items.len(), 2);
    assert!(closed.items.is_empty());
}

#[test]
fn a_long_list_or_a_short_panel_shows_the_first_open_item() {
    let titles: Vec<_> = (0..10).map(|n| format!("Step {n}")).collect();
    let items = |done: usize| -> Vec<_> {
        let titles = titles.iter().enumerate();
        titles
            .map(|(n, title)| (title.as_str(), if n < done { "completed" } else { "" }))
            .collect()
    };
    let shown = |done, rows| list(&items(done)).lines(true, rows);

    let lines = shown(3, 20);
    assert_eq!(lines.len(), 7);
    assert_eq!(lines[1], "   [x] Step 2");
    assert_eq!(lines[6], "   [ ] Step 7");
    assert_eq!(shown(10, 20)[1], "   [x] Step 4");

    assert_eq!(
        shown(3, 3),
        [" ▾ To-do (3/10)", "   [x] Step 2", "   [ ] Step 3"]
    );
    assert_eq!(shown(3, 2), [" ▾ To-do (3/10)", "   [ ] Step 3"]);
    assert_eq!(shown(3, 1), [" ▾ To-do (3/10)"]);
    assert!(shown(3, 0).is_empty());
    assert!(list(&items(3)).lines(false, 0).is_empty());
}

fn screen(app: &App, state: &mut TuiState, width: u16, height: u16) -> Vec<String> {
    let backend = ratatui::backend::TestBackend::new(width, height);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    let theme = Theme::default_theme();
    terminal
        .draw(|frame| {
            crate::tui::render(frame, app, state, &theme);
            approval_prompt::render(frame, state, &theme);
        })
        .unwrap();
    let rows = terminal.backend().buffer().content();
    rows.chunks(usize::from(width))
        .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>())
        .map(|row| row.trim_end().to_string())
        .collect()
}

fn todo_event(kind: &str, todo: Value) -> Event {
    Event::StreamChunk(StreamChunk {
        delta: Some(hermes_core::StreamDelta {
            content: None,
            tool_calls: None,
            extra: Some(json!({"ui_event": kind, "tool": "todo", "todo": todo})),
        }),
        finish_reason: None,
        usage: None,
    })
}

#[test]
fn the_panel_gives_way_before_the_reply_the_message_box_and_an_approval() {
    if !crate::isolated_test_profile::enter(
        "tui::todo_panel::tests::the_panel_gives_way_before_the_reply_the_message_box_and_an_approval",
    ) {
        return;
    }
    let mut app = build_test_app(&hermes_config::hermes_home());
    let mut state = TuiState::default();
    screen(&app, &mut state, 60, 18);
    state.begin_processing_cycle("test");
    let long = "Rest ".repeat(100);
    for (kind, todo) in [
        (
            "tool_complete",
            json!({"status": "ok", "id": "a", "title": "Rake"}),
        ),
        (
            "tool_complete",
            json!({"status": "ok", "id": "b", "title": long}),
        ),
        (
            "tool_start",
            json!({"action": "update", "id": "a", "status": "completed"}),
        ),
        (
            "tool_complete",
            json!({"status": "ok", "id": "a", "action": "updated"}),
        ),
    ] {
        process_stream_lane_event(&mut app, &mut state, todo_event(kind, todo));
    }
    assert!(state
        .recent_activity
        .iter()
        .any(|line| line.contains("▶ todo")));
    assert!(state.active_tools.is_empty());
    state.stream_buffer = "Newest words".to_string();
    state.input = "Unsent words".to_string();

    // The header takes 1 row, the conversation 10, the message box 3 and the status bar 1.
    let shown = screen(&app, &mut state, 60, 18);
    assert_eq!(shown[11..13], [" ▾ To-do (1/2)", "   [x] Rake"]);
    assert!(shown[13].starts_with("   [ ] Rest Rest"), "{}", shown[13]);
    assert!(shown[13].ends_with('…'), "{}", shown[13]);
    assert!(shown[10].starts_with('└'), "{}", shown[10]);
    let shown = screen(&app, &mut state, 60, 16);
    assert_eq!(shown[11], " ▾ To-do (1/2)");
    assert!(!shown.concat().contains("[ ] Rest"));
    for height in [18, 16, 15, 12] {
        let shown = screen(&app, &mut state, 60, height).concat();
        assert_eq!(shown.contains("To-do"), height > 15, "{height}");
        assert!(shown.contains("Newest words"), "{height}: {shown}");
        assert!(shown.contains("Unsent words"), "{height}: {shown}");
    }

    let (request, _answered) = crate::app::ApprovalRequest::new(
        json!({"command": "chmod 777 fixture"}),
        "/srv".to_string(),
    );
    state.approvals.push(request);
    let shown = screen(&app, &mut state, 60, 16).concat();
    assert!(shown.contains("Allow this command?"), "{shown}");
    assert!(shown.contains("chmod 777 fixture"), "{shown}");
}

#[test]
fn an_earlier_sessions_list_goes_before_the_first_draw() {
    if !crate::isolated_test_profile::enter(
        "tui::todo_panel::tests::an_earlier_sessions_list_goes_before_the_first_draw",
    ) {
        return;
    }
    let mut app = build_test_app(&hermes_config::hermes_home());
    let mut state = TuiState::default();
    screen(&app, &mut state, 60, 24);
    let session = std::mem::take(&mut state.todos).session;
    state.todos = list(&[("Rake", "completed"), ("Rest", "pending")]);
    state.todos.session = session;
    let count = " ▸ To-do (1/2) · 1 still pending";
    assert!(screen(&app, &mut state, 60, 24).contains(&count.to_string()));

    // A new ID during a turn keeps the list.
    state.processing = true;
    app.session_id = "continued".to_string();
    screen(&app, &mut state, 60, 24);
    state.processing = false;
    assert!(screen(&app, &mut state, 60, 24).contains(&count.to_string()));

    app.session_id = "another".to_string();
    let shown = screen(&app, &mut state, 60, 24);
    assert!(!shown.concat().contains("To-do"));
    // The list left no gap above the message box.
    assert!(shown[19].starts_with('└'), "{}", shown[19]);
}
