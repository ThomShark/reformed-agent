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

/// Draws `app` in a new state and then gives its messages `times`.
fn drawn_with(app: &App, times: &[&str]) -> TuiState {
    let mut state = TuiState {
        show_timestamps: true,
        ..TuiState::default()
    };
    draw(app, &mut state);
    assert_eq!(state.message_times.len(), times.len());
    for (row, time) in state.message_times.iter_mut().zip(times) {
        row.1 = time.to_string();
    }
    state
}

/// The time of each shown message, with `now` for one of the present day.
fn shown_times(state: &TuiState) -> Vec<&str> {
    let times = state.message_times.iter().map(|(_, time)| time.as_str());
    times
        .map(|time| if time.len() == 8 { "now" } else { time })
        .collect()
}

fn headings(state: &TuiState) -> Vec<String> {
    let lines = state.transcript_cache.lines.iter().map(Line::to_string);
    lines.filter(|line| line.contains('╭')).collect()
}

fn turn(prompt: &str) -> [Message; 2] {
    [Message::user(prompt), Message::assistant("Done.")]
}

fn save(store: &SessionPersistence, id: &str, messages: &[Message]) {
    store
        .persist_session(id, messages, None, Some("cli"), None, None)
        .unwrap();
}

#[test]
fn a_time_from_an_earlier_day_carries_its_date() {
    let at = |text: &str| text.parse::<jiff::Zoned>().unwrap();
    let now = at("2026-12-24T09:05:07+00:00[UTC]");
    assert_eq!(time_label(&now, &now), "09:05:07");
    let earlier = at("2026-12-23T23:59:58+00:00[UTC]");
    assert_eq!(time_label(&earlier, &now), "2026-12-23 23:59");
}

#[test]
fn messages_show_when_they_arrived_and_not_when_they_were_drawn() {
    if !crate::isolated_test_profile::enter(
        "tui::rendering::message_times::tests::messages_show_when_they_arrived_and_not_when_they_were_drawn",
    ) {
        return;
    }
    let mut app = build_test_app(&hermes_config::hermes_home());
    let store = SessionPersistence::new(&app.state_root);
    // More than 1 page of rows, with equal texts.
    let many: Vec<Message> = (0..250)
        .map(|n| Message::assistant(format!("saved {}", n / 2)))
        .collect();
    save(&store, &app.session_id, &many);
    let years_later = "2090-01-02T03:04:05+00:00[UTC]".parse().unwrap();
    let times = saved_message_times(&store, &app.session_id, &years_later);
    let keys: Vec<u64> = times.iter().map(|(key, _)| *key).collect();
    assert_eq!(keys, message_time_keys(&many));
    // `2026-12-24 03:04`, as it is not from `years_later`.
    assert!(times.iter().all(|(_, time)| time.len() == 16), "{times:?}");

    let mut state = TuiState::default();
    app.messages = many;
    app.messages.push(Message::assistant("never saved"));
    draw(&app, &mut state);
    let shown = shown_times(&state);
    assert_eq!(shown.len(), 251);
    assert!(shown[..250].iter().all(|time| !time.is_empty()));
    assert_eq!(shown[250], "");

    // The time is from the arrival, even if the labels are shown later.
    app.messages.push(Message::user("just typed"));
    draw(&app, &mut state);
    assert_eq!(shown_times(&state)[251], "now");
    state.message_times[251].1 = "earlier".to_string();
    state.show_timestamps = true;
    draw(&app, &mut state);
    assert_eq!(headings(&state)[250], " ╭ ● REFORMED");
    assert!(headings(&state)[251].ends_with("USER  earlier"));

    // A later equal message has its own time.
    app.messages.push(Message::user("just typed"));
    draw(&app, &mut state);
    assert_eq!(state.message_times[251].1, "earlier");
    assert_eq!(shown_times(&state)[252], "now");

    // Another session starts afresh.
    app.session_id = "another".to_string();
    app.messages.clear();
    draw(&app, &mut state);
    assert!(state.message_times.is_empty());
    app.messages.push(Message::user("just typed"));
    draw(&app, &mut state);
    assert_eq!(shown_times(&state), ["now"]);
}

#[test]
fn times_stay_with_their_message_or_go() {
    let key = |text: &&str| message_time_key("user", Some(text), None);
    let before = [("a", "1"), ("b", "2"), ("a", "3")].map(|(text, time)| (key(&text), time.into()));
    let carried = |kept: usize, now: &[&str]| -> Vec<String> {
        let times = carry_times(&before, kept, now.iter().map(key).collect(), "new");
        times.into_iter().map(|(_, time)| time).collect()
    };
    let all = usize::MAX;
    assert_eq!(carried(all, &["a", "b", "a"]), ["1", "2", "3"]);
    assert_eq!(carried(all, &["a", "b", "a", "b"]), ["1", "2", "3", "new"]);
    assert_eq!(
        carried(1, &["a", "b", "a", "b"]),
        ["1", "new", "new", "new"]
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
    let mut state = drawn_with(&app, &["09:00", "09:01"]);
    draw(&app, &mut state);
    assert_eq!(app.undo_last().as_deref(), Some("run it"));
    draw(&app, &mut state);
    app.messages = turn("run it").to_vec();
    draw(&app, &mut state);
    assert_eq!(shown_times(&state), ["now", "now"]);
    assert!(headings(&state).iter().all(|line| !line.contains("09:0")));

    // A compaction drops the first of 2 equal prompts and the next turn repeats it.
    app.messages = [turn("continue"), turn("continue")].concat();
    let mut state = drawn_with(&app, &["09:00", "09:01", "10:00", "10:01"]);
    app.messages.drain(..2);
    app.messages.insert(0, Message::system("summary"));
    draw(&app, &mut state);
    assert_eq!(shown_times(&state), ["", ""]);
    app.messages.push(Message::user("continue"));
    draw(&app, &mut state);
    assert_eq!(shown_times(&state), ["", "", "now"]);
}

#[test]
fn a_message_that_a_command_sent_or_loaded_again_loses_its_time() {
    if !crate::isolated_test_profile::enter(
        "tui::rendering::message_times::tests::a_message_that_a_command_sent_or_loaded_again_loses_its_time",
    ) {
        return;
    }
    let mut app = build_test_app(&hermes_config::hermes_home());
    app.messages = turn("first").to_vec();
    app.messages.insert(0, Message::system("not shown"));
    app.push_ui_assistant("note");
    app.messages.extend(turn("again"));
    let mut state = drawn_with(&app, &["1", "2", "3", "4", "5"]);
    forget_redone_times(&mut state, &mut app);
    assert_eq!(shown_times(&state), ["1", "2", "3", "4", "5"]);

    // `/retry` with no provider: the prompt was sent again, and the note before it was not.
    let runtime = tokio::runtime::Runtime::new().unwrap();
    assert!(runtime.block_on(app.retry_last()).is_err());
    assert_eq!(app.history_redone_from, Some(3));
    app.messages.truncate(4);
    app.messages.push(Message::assistant("Done."));
    forget_redone_times(&mut state, &mut app);
    assert_eq!(app.history_redone_from, None);
    assert_eq!(shown_times(&state), ["1", "2", "3", "", ""]);
    app.push_ui_assistant("retried");
    draw(&app, &mut state);
    assert_eq!(shown_times(&state), ["1", "2", "3", "", "", "now"]);
    assert_eq!(headings(&state)[2], " ╭ ● REFORMED  3");
    assert!(headings(&state)[3].ends_with("USER"));

    // The rows of a copy have the time of the copying, not of the messages.
    let copied = turn("copied").to_vec();
    crate::commands::continue_saved_chat(&mut app, "copy", None, copied, None);
    let store = SessionPersistence::new(&app.state_root);
    let saved = saved_message_times(&store, &app.session_id, &jiff::Zoned::now());
    assert!(saved.len() == 2 && !saved[0].1.is_empty());
    forget_redone_times(&mut state, &mut app);
    assert_eq!(state.entered_session, app.session_id);
    let shown = shown_times(&state);
    assert_eq!(shown[..2], ["", ""]);
    assert!(!shown.contains(&"now"));
}

#[test]
fn a_saved_time_from_a_later_save_does_not_show() {
    if !crate::isolated_test_profile::enter(
        "tui::rendering::message_times::tests::a_saved_time_from_a_later_save_does_not_show",
    ) {
        return;
    }
    let store = SessionPersistence::new(hermes_config::hermes_home());
    let shown = |id: &str, saves: &[Vec<Message>]| -> Vec<bool> {
        for messages in saves {
            save(&store, id, messages);
        }
        saved_message_times(&store, id, &jiff::Zoned::now())
            .iter()
            .map(|(_, time)| !time.is_empty())
            .collect()
    };
    let one = [vec![Message::system("prompt")], turn("a").to_vec()].concat();
    let two = [one.clone(), turn("c").to_vec()].concat();
    assert_eq!(shown("turns", &[one.clone(), two.clone()]), [true; 4]);
    // 2 prompts in 1 save, and a save that starts with an older reply.
    assert_eq!(shown("copy", &[two.clone()]), [false; 4]);
    let mut pruned = two.clone();
    pruned[2] = Message::assistant("Shortened.");
    assert_eq!(
        shown("pruned", &[one.clone(), two.clone(), pruned]),
        [true, false, false, false]
    );
    // After a compaction, only the turns saved later have a time.
    let compacted = hermes_agent::context::ContextCompressor::new(2).compress(&two);
    let summary = compacted.iter().find(|msg| msg.name.is_some()).unwrap();
    assert_eq!(summary.name.as_deref(), Some(SUMMARY_NAME));
    let later = [compacted.clone(), turn("e").to_vec()].concat();
    assert_eq!(
        shown("compacted", &[one, two, compacted, later]),
        [false, false, true, true]
    );
}

#[test]
fn a_message_without_text_keeps_the_times_after_it() {
    let mut called = Message::assistant("");
    let empty = message_time_keys(std::slice::from_ref(&called));
    called.content = None;
    assert_eq!(message_time_keys(&[called]), empty);
}
