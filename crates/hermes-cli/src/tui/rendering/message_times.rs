// SPDX-License-Identifier: MIT
// See LICENSE and NOTICE for copyright notices and Reformed Agent attribution.

//! When each message arrived, for the `/timestamps` labels.

use hermes_agent::SessionPersistence;
use jiff::{civil::Date, tz::TimeZone, Timestamp};

use super::*;

/// The name that a compaction gives its summary.
const SUMMARY_NAME: &str = "reformed_context_summary";

/// What tells one shown message from another: who wrote it, its text and the call it answers.
fn message_time_key(role: &str, text: Option<&str>, call: Option<&str>) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    // A saved session can hold no text where the conversation has an empty one.
    (role, text.unwrap_or_default(), call.unwrap_or_default()).hash(&mut hasher);
    hasher.finish()
}

/// The keys of the messages that the conversation shows, which leaves out system messages.
pub(in crate::tui) fn message_time_keys(messages: &[Message]) -> Vec<u64> {
    messages
        .iter()
        .filter(|msg| msg.role != hermes_core::MessageRole::System)
        .map(|msg| {
            let role = format!("{:?}", msg.role).to_ascii_lowercase();
            message_time_key(&role, msg.content.as_deref(), msg.tool_call_id.as_deref())
        })
        .collect()
}

/// The time of day, with the date in front of an earlier day's.
pub(in crate::tui) fn time_label(at: Timestamp, today: Date) -> String {
    let at = at.to_zoned(TimeZone::system());
    let format = if at.date() == today {
        "%H:%M:%S"
    } else {
        "%Y-%m-%d %H:%M"
    };
    at.strftime(format).to_string()
}

/// Take up a new day, as the lines drawn before it have labels without a date. True if it is new.
pub(in crate::tui) fn start_day(state: &mut TuiState, today: Date) -> bool {
    let is_new = std::mem::replace(&mut state.labels_day, today) != today;
    if is_new {
        state.transcript_cache = TranscriptCache::default();
    }
    is_new
}

/// Give the messages with the keys `now` their times. One of the first `kept` that has not moved
/// keeps its time from `before`. If only new messages follow, those get `arrived`. After any other
/// change a time could belong to another message, so new messages get none and neither does one
/// with an equal further on in `before`: either of the two may be the one that is left.
fn carry_times(
    before: &[(u64, Option<Timestamp>)],
    kept: usize,
    now: Vec<u64>,
    arrived: Option<Timestamp>,
) -> Vec<(u64, Option<Timestamp>)> {
    let same = before
        .iter()
        .zip(&now)
        .take_while(|((old, _), new)| old == *new)
        .count();
    let only_added = same == before.len();
    now.into_iter()
        .enumerate()
        .map(|(at, key)| {
            let time = if at < same.min(kept)
                && (only_added || before[at + 1..].iter().all(|(old, _)| *old != key))
            {
                before[at].1
            } else {
                arrived.filter(|_| only_added)
            };
            (key, time)
        })
        .collect()
}

/// The times kept with a saved session's messages. One is missing when the message was older than
/// the save that wrote it.
fn saved_message_times(
    store: &SessionPersistence,
    session_id: &str,
) -> Vec<(u64, Option<Timestamp>)> {
    let load = |before| {
        store
            .load_transcript_page_backward(session_id, before, usize::MAX)
            .ok()
    };
    let newest_first: Vec<_> =
        std::iter::successors(load(None), |page| load(Some(page.next_cursor?))).collect();
    let rows: Vec<_> = newest_first
        .into_iter()
        .rev()
        .flat_map(|page| page.messages)
        .collect();
    let parse = |at: &str| at.parse::<Timestamp>().ok();
    let created = store.get_session_created_at(session_id).ok();
    let created = created.and_then(|at| parse(&at));
    rows.chunk_by(|a, b| a.created_at == b.created_at)
        .enumerate()
        .flat_map(|(index, save)| {
            let shown = || save.iter().filter(|row| row.role != "system");
            // A save after a turn starts with its prompt or goes on after it. Any other save wrote
            // older messages again, as the one after a compaction does.
            let one_turn = shown().skip(1).all(|row| row.role != "user")
                && save
                    .iter()
                    .all(|row| row.name.as_deref() != Some(SUMMARY_NAME));
            // The first save also makes the session. If the first messages are newer, a change
            // such as a new `/objective` wrote all of them again.
            let is_first_save = |at: Timestamp| {
                created.is_some_and(|created| at.duration_since(created).as_secs() < 1)
            };
            let time = parse(&save[0].created_at)
                .filter(|at| one_turn && (index > 0 || is_first_save(*at)));
            shown().map(move |row| {
                let (text, call) = (row.content.as_deref(), row.tool_call_id.as_deref());
                (message_time_key(&row.role, text, call), time)
            })
        })
        .collect()
}

/// Take up the session on screen when it changes.
pub(in crate::tui) fn enter_session(app: &App, state: &mut TuiState, transcript: &[Message]) {
    if state.entered_session == app.session_id {
        return;
    }
    state.entered_session.clone_from(&app.session_id);
    state.transcript_cache = TranscriptCache::default();
    let saved = if app.messages.is_empty() {
        Vec::new()
    } else {
        let store = SessionPersistence::new(&app.state_root);
        saved_message_times(&store, &app.session_id)
    };
    // A message that was here already did not arrive now.
    state.message_times = carry_times(&saved, usize::MAX, message_time_keys(transcript), None);
}

pub(in crate::tui) fn stamp_new_messages(state: &mut TuiState, transcript: &[Message]) {
    let keys = message_time_keys(transcript);
    let arrived = Some(Timestamp::now());
    state.message_times = carry_times(&state.message_times, usize::MAX, keys, arrived);
}

/// Forget the times from `app.messages[from]` on: those messages were sent or loaded again.
pub(in crate::tui) fn forget_times(state: &mut TuiState, app: &App, from: usize) {
    let notes = app.ui_messages.iter().filter(|note| note.insert_at <= from);
    let kept = app
        .messages
        .iter()
        .take(from)
        .chain(notes.map(|note| &note.message))
        .filter(|msg| msg.role != hermes_core::MessageRole::System)
        .count();
    let keys = message_time_keys(&app.transcript_messages());
    state.message_times = carry_times(&state.message_times, kept, keys, None);
    // The drawn lines hold the old times.
    state.transcript_cache = TranscriptCache::default();
}

/// Forget the times of messages that a command sent or loaded again.
pub(in crate::tui) fn forget_redone_times(state: &mut TuiState, app: &mut App) {
    if let Some(from) = app.history_redone_from.take() {
        enter_session(app, state, &app.transcript_messages());
        forget_times(state, app, from);
    }
}

#[cfg(test)]
#[path = "../tests/message_times_contract.rs"]
mod tests;
