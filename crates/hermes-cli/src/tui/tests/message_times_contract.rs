// SPDX-License-Identifier: MIT
// See LICENSE and NOTICE for copyright notices and Reformed Agent attribution.

use super::*;
use crate::tui::tests::build_test_app;

fn draw(app: &App, state: &mut TuiState) {
    let backend = ratatui::backend::TestBackend::new(80, 24);
    let theme = Theme::default_theme();
    ratatui::Terminal::new(backend)
        .unwrap()
        .draw(|frame| render(frame, app, state, &theme))
        .unwrap();
}

/// Second `n`, which `shown_times` shows as `n`.
fn second(n: usize) -> Option<Timestamp> {
    Some(Timestamp::from_second(n as i64).unwrap())
}

/// Draws the `shown` messages of `app` in a new state and then gives them the times 1, 2 and so on.
fn drawn_with(app: &App, shown: usize) -> TuiState {
    let mut state = TuiState {
        show_timestamps: true,
        ..TuiState::default()
    };
    draw(app, &mut state);
    assert_eq!(state.message_times.len(), shown);
    for (row, n) in state.message_times.iter_mut().zip(1..) {
        row.1 = second(n);
    }
    state
}

/// The time of each shown message: that of `second`, `now` or nothing.
fn shown_times(state: &TuiState) -> Vec<String> {
    let times = state.message_times.iter().map(|(_, time)| match time {
        Some(time) if time.as_second() < 100 => time.as_second().to_string(),
        Some(_) => "now".to_string(),
        None => String::new(),
    });
    times.collect()
}

fn headings(state: &TuiState) -> Vec<String> {
    let lines = state.transcript_cache.lines.iter().map(Line::to_string);
    lines.filter(|line| line.contains('╭')).collect()
}

fn turn(prompt: &str) -> [Message; 2] {
    [Message::user(prompt), Message::assistant("Done.")]
}

#[test]
fn a_time_from_an_earlier_day_carries_its_date() {
    let day = jiff::civil::date(2026, 12, 23);
    let late = day.at(23, 59, 58, 0).to_zoned(TimeZone::system()).unwrap();
    assert_eq!(time_label(late.timestamp(), day), "23:59:58");
    let next_day = day.tomorrow().unwrap();
    assert_eq!(time_label(late.timestamp(), next_day), "2026-12-23 23:59");
}

#[test]
fn a_chat_left_open_past_midnight_adds_the_date_to_its_times() {
    if !crate::isolated_test_profile::enter(
        "tui::rendering::message_times::tests::a_chat_left_open_past_midnight_adds_the_date_to_its_times",
    ) {
        return;
    }
    let mut app = build_test_app(&hermes_config::hermes_home());
    app.messages = turn("run it").to_vec();
    let mut state = drawn_with(&app, 2);
    let day = jiff::civil::date(2026, 12, 23);
    let late = day.at(23, 50, 12, 0).to_zoned(TimeZone::system()).unwrap();
    state.message_times[0].1 = Some(late.timestamp());
    assert!(start_day(&mut state, day));
    draw(&app, &mut state);
    assert!(headings(&state)[0].ends_with("USER  23:50:12"));

    // The lines are drawn again on a new day only.
    assert!(!start_day(&mut state, day));
    assert_eq!(state.transcript_cache.total_messages, 2);
    assert!(start_day(&mut state, day.tomorrow().unwrap()));
    draw(&app, &mut state);
    assert!(headings(&state)[0].ends_with("USER  2026-12-23 23:50"));
}

#[test]
fn messages_show_when_they_arrived_and_not_when_they_were_drawn() {
    if !crate::isolated_test_profile::enter(
        "tui::rendering::message_times::tests::messages_show_when_they_arrived_and_not_when_they_were_drawn",
    ) {
        return;
    }
    let mut app = build_test_app(&hermes_config::hermes_home());
    app.messages = turn("run it").to_vec();
    let mut state = drawn_with(&app, 2);

    // The time is from the arrival, even if the labels are shown later.
    state.show_timestamps = false;
    draw(&app, &mut state);
    assert!(headings(&state)[0].ends_with("USER"));
    state.show_timestamps = true;
    draw(&app, &mut state);
    let label = time_label(second(1).unwrap(), state.labels_day);
    assert!(headings(&state)[0].ends_with(&format!("USER  {label}")));

    // A later equal message has its own time.
    app.messages.push(Message::user("run it"));
    draw(&app, &mut state);
    assert_eq!(shown_times(&state), ["1", "2", "now"]);
}

#[test]
fn a_resumed_chat_shows_a_time_on_new_messages_only() {
    if !crate::isolated_test_profile::enter(
        "tui::rendering::message_times::tests::a_resumed_chat_shows_a_time_on_new_messages_only",
    ) {
        return;
    }
    let mut app = build_test_app(&hermes_config::hermes_home());
    // The open chat starts like the one that is loaded.
    app.messages = turn("run it").to_vec();
    let mut state = drawn_with(&app, 2);
    let loaded = [turn("run it"), turn("again")].concat();
    crate::commands::continue_saved_chat(&mut app, "chat", Some("chat"), loaded, None);
    forget_redone_times(&mut state, &mut app);
    draw(&app, &mut state);
    assert_eq!(shown_times(&state), [""; 4]);
    assert!(headings(&state)[0].ends_with("USER"));

    app.messages.push(Message::user("again"));
    draw(&app, &mut state);
    assert_eq!(shown_times(&state), ["", "", "", "", "now"]);
    let label = time_label(state.message_times[4].1.unwrap(), state.labels_day);
    assert!(headings(&state)[4].ends_with(&format!("USER  {label}")));
}

#[test]
fn times_stay_with_their_message_or_go() {
    let key = |text: &&str| message_time_keys(&[Message::user(*text)])[0];
    let before = [("a", 1), ("b", 2), ("a", 3)].map(|(text, time)| (key(&text), second(time)));
    let carried = |kept: usize, now: &[&str]| -> Vec<String> {
        let keys = now.iter().map(key).collect();
        let state = TuiState {
            message_times: carry_times(&before, kept, keys, Some(Timestamp::now())),
            ..TuiState::default()
        };
        shown_times(&state)
    };
    let all = usize::MAX;
    assert_eq!(carried(all, &["a", "b", "a"]), ["1", "2", "3"]);
    assert_eq!(carried(all, &["a", "b", "a", "b"]), ["1", "2", "3", "now"]);
    assert_eq!(
        carried(1, &["a", "b", "a", "b"]),
        ["1", "now", "now", "now"]
    );
    // Either `a` may be the one that is left, and `c` may be older than now.
    assert_eq!(carried(all, &["a"]), [""]);
    assert_eq!(carried(all, &["a", "b"]), ["", "2"]);
    assert_eq!(carried(all, &["b", "a", "c"]), ["", "", ""]);
    assert_eq!(carried(all, &["a", "b", "c", "a"]), ["", "2", "", ""]);

    // Who wrote a message and the call it answers tell equal texts apart. System messages are not
    // shown.
    let keys = message_time_keys(&[
        Message::system("a"),
        Message::user("a"),
        Message::assistant("a"),
        Message::tool_result("1", "a"),
        Message::tool_result("2", "a"),
    ]);
    assert_eq!(keys[0], key(&"a"));
    assert_eq!(keys.iter().collect::<HashSet<_>>().len(), 4);
}

#[test]
fn a_removed_message_never_leaves_its_time_to_an_equal_one() {
    if !crate::isolated_test_profile::enter(
        "tui::rendering::message_times::tests::a_removed_message_never_leaves_its_time_to_an_equal_one",
    ) {
        return;
    }
    let mut app = build_test_app(&hermes_config::hermes_home());

    // `/undo`, then the same prompt again.
    app.messages = turn("run it").to_vec();
    let mut state = drawn_with(&app, 2);
    draw(&app, &mut state);
    assert_eq!(app.undo_last().as_deref(), Some("run it"));
    draw(&app, &mut state);
    app.messages = turn("run it").to_vec();
    draw(&app, &mut state);
    assert_eq!(shown_times(&state), ["now", "now"]);
    let old = second(1)
        .unwrap()
        .to_zoned(TimeZone::system())
        .date()
        .to_string();
    assert!(headings(&state).iter().all(|line| !line.contains(&old)));

    // A compaction drops the first of 2 equal prompts and the next turn repeats it.
    app.messages = [turn("continue"), turn("continue")].concat();
    let mut state = drawn_with(&app, 4);
    app.messages.drain(..2);
    app.messages.insert(0, Message::system("summary"));
    draw(&app, &mut state);
    assert_eq!(shown_times(&state), ["", ""]);
    app.messages.push(Message::user("continue"));
    draw(&app, &mut state);
    assert_eq!(shown_times(&state), ["", "", "now"]);
}

#[test]
fn a_retried_message_loses_its_time() {
    if !crate::isolated_test_profile::enter(
        "tui::rendering::message_times::tests::a_retried_message_loses_its_time",
    ) {
        return;
    }
    let mut app = build_test_app(&hermes_config::hermes_home());
    app.messages = turn("first").to_vec();
    app.messages.insert(0, Message::system("not shown"));
    app.push_ui_assistant("note");
    app.messages.extend(turn("again"));
    let mut state = drawn_with(&app, 5);
    forget_redone_times(&mut state, &mut app);
    assert_eq!(shown_times(&state), ["1", "2", "3", "4", "5"]);

    // `/retry` with no provider: the prompt was sent again, and the note before it was not.
    let runtime = tokio::runtime::Runtime::new().unwrap();
    assert!(runtime.block_on(app.retry_last()).is_err());
    assert_eq!(app.history_redone_from, Some(4));
    app.messages.truncate(4);
    app.messages.push(Message::assistant("Done."));
    forget_redone_times(&mut state, &mut app);
    assert_eq!(app.history_redone_from, None);
    assert_eq!(shown_times(&state), ["1", "2", "3", "", ""]);
    app.push_ui_assistant("retried");
    draw(&app, &mut state);
    assert_eq!(shown_times(&state), ["1", "2", "3", "", "", "now"]);
    let label = time_label(second(3).unwrap(), state.labels_day);
    assert_eq!(headings(&state)[2], format!(" ╭ ● REFORMED  {label}"));
    assert!(headings(&state)[3].ends_with("USER"));
}
