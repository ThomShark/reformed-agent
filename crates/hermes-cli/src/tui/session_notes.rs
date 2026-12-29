// SPDX-License-Identifier: MIT
// See LICENSE and NOTICE for copyright notices and Reformed Agent attribution.

//! What the interface says as it opens and after it closes.

use std::path::Path;

use hermes_agent::vertex::VERTEX_PROVIDER_ID;
use hermes_provider_runtime::provider_runtime_diagnostic_with_auth_resolver;

use super::*;

/// Tell a new user what to do when no model can answer.
pub(super) fn show_setup_notice(app: &mut App) {
    let route = provider_runtime_diagnostic_with_auth_resolver(
        &app.config,
        &app.current_model,
        Some(&crate::app::provider_oauth_token_from_auth_state),
    );
    // Vertex can find its sign-in later, in a way that this check does not see.
    if route.api_key_present
        || route.local_no_key_allowed
        || route.runtime_provider == VERTEX_PROVIDER_ID
    {
        return;
    }
    app.push_ui_assistant(format!(
        "The model provider `{}` is not set up yet, so it cannot answer messages.\n\
         Close this with `Ctrl+C` and run `reformed setup`, or type `/model` to choose \
         another provider.",
        route.requested_provider
    ));
}

/// The folder as an argument that cmd.exe, PowerShell and Unix shells all read as written, if
/// there is one.
fn quoted_for_any_shell(folder: &Path) -> Option<String> {
    let folder = folder.to_str()?;
    let is_plain = folder
        .chars()
        .all(|ch| ch.is_alphanumeric() || " -_.:/\\~()".contains(ch));
    // A Unix shell reads `\\` as 1 backslash and `\"` as a quotation mark.
    let is_literal = is_plain && !folder.contains("\\\\") && !folder.ends_with('\\');
    is_literal.then(|| format!("\"{folder}\""))
}

/// How to reopen the conversation just closed. Empty when nothing of it was saved, or when its
/// name could upset a terminal. Only the session is named when shells differ on how to write its
/// folder.
pub(super) fn resume_hint(app: &App) -> String {
    let id = &app.session_id;
    let is_plain = !id.starts_with('-')
        && id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || "-_.".contains(ch));
    let was_used = app
        .messages
        .iter()
        .any(|msg| msg.role == hermes_core::MessageRole::User);
    let snapshot = app.state_root.join("sessions").join(format!("{id}.json"));
    // A first turn that failed leaves the snapshot from the start, which holds no messages.
    if !is_plain
        || !was_used
        || !snapshot.is_file()
        || App::snapshot_file_is_empty_session(&snapshot, id)
    {
        return String::new();
    }
    let usual_home = hermes_config::user_home_dir().join(".reformed-agent");
    let home = if app.state_root == usual_home {
        String::new()
    } else if let Some(folder) = quoted_for_any_shell(&app.state_root) {
        format!("-C {folder} ")
    } else {
        return format!("This session is saved as:\n  {id}\n");
    };
    format!("Resume this session with:\n  reformed {home}resume {id}\n")
}

#[cfg(test)]
#[path = "tests/session_notes_contract.rs"]
mod tests;
