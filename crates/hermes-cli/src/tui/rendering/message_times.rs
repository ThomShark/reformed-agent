// SPDX-License-Identifier: MIT
// See LICENSE and NOTICE for copyright notices and Reformed Agent attribution.

//! When each message arrived, for the `/timestamps` labels.

use jiff::{civil::Date, tz::TimeZone, Timestamp};

use super::*;

/// What tells one shown message from another: who wrote it, its text and the call it answers. A
/// system message is not shown.
pub(in crate::tui) fn message_time_keys(messages: &[Message]) -> Vec<u64> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    messages
        .iter()
        .filter(|msg| msg.role != hermes_core::MessageRole::System)
        .map(|msg| {
            let mut hasher = DefaultHasher::new();
            (msg.role as u8, &msg.content, &msg.tool_call_id).hash(&mut hasher);
            hasher.finish()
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

pub(in crate::tui) fn stamp_new_messages(state: &mut TuiState, transcript: &[Message]) {
    let keys = message_time_keys(transcript);
    let arrived = Some(Timestamp::now());
    state.message_times = carry_times(&state.message_times, usize::MAX, keys, arrived);
}

/// Forget the times of messages that a command sent or loaded again.
pub(in crate::tui) fn forget_redone_times(state: &mut TuiState, app: &mut App) {
    let Some(from) = app.history_redone_from.take() else {
        return;
    };
    let transcript = app.transcript_messages();
    let kept = message_time_keys(&transcript[..from.min(transcript.len())]).len();
    let keys = message_time_keys(&transcript);
    state.message_times = carry_times(&state.message_times, kept, keys, None);
    // The drawn lines hold the old times.
    state.transcript_cache = TranscriptCache::default();
}

#[cfg(test)]
#[path = "../tests/message_times_contract.rs"]
mod tests;
