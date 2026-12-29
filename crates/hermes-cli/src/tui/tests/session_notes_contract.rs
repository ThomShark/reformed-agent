// SPDX-License-Identifier: MIT
// See LICENSE and NOTICE for copyright notices and Reformed Agent attribution.

use super::*;
use crate::tui::tests::build_test_app;

#[test]
fn a_notice_explains_what_to_do_when_the_provider_is_not_set_up() {
    if !crate::isolated_test_profile::enter(
        "tui::session_notes::tests::a_notice_explains_what_to_do_when_the_provider_is_not_set_up",
    ) {
        return;
    }
    let mut app = build_test_app(&hermes_config::hermes_home());
    let made_up = hermes_config::LlmProviderConfig {
        base_url: Some("https://models.example".into()),
        api_key: Some("made-up".into()),
        ..Default::default()
    };
    std::sync::Arc::make_mut(&mut app.config)
        .llm_providers
        .insert("custom".into(), made_up);
    let mut notices = |model: &str| -> Vec<String> {
        app.ui_messages.clear();
        app.current_model = model.to_string();
        show_setup_notice(&mut app);
        let notes = app.ui_messages.iter();
        notes
            .filter_map(|note| note.message.content.clone())
            .collect()
    };
    for ready in [
        "custom:example-model",
        "ollama-local:example-model",
        "moa:default",
        "vertex:example-model",
    ] {
        assert_eq!(notices(ready), [""; 0], "{ready}");
    }
    let shown = notices("openai:example-model");
    assert_eq!(shown.len(), 1);
    assert!(shown[0].starts_with("The model provider `openai` is not set up yet"));
    assert!(shown[0].contains("run `reformed setup`"), "{shown:?}");
}

#[test]
fn the_exit_hint_names_a_saved_session_and_nothing_unsafe() {
    if !crate::isolated_test_profile::enter(
        "tui::session_notes::tests::the_exit_hint_names_a_saved_session_and_nothing_unsafe",
    ) {
        return;
    }
    let user_home = hermes_config::user_home_dir();
    let usual = user_home.join(".reformed-agent");
    let mut app = build_test_app(&usual);
    app.state_root = usual;
    app.session_id = "2026_a-1.b".to_string();
    let hint = "Resume this session with:\n  reformed resume 2026_a-1.b\n";

    // Nothing is saved, then only the snapshot from the start, then a chat with no prompt.
    app.messages = vec![Message::user("hello")];
    assert_eq!(resume_hint(&app), "");
    let prompts = std::mem::take(&mut app.messages);
    let snapshot = app.persist_session_snapshot(None).unwrap();
    app.messages = prompts;
    assert_eq!(resume_hint(&app), "");
    app.messages = vec![Message::assistant("hello")];
    app.persist_session_snapshot(None).unwrap();
    assert_eq!(resume_hint(&app), "");
    app.messages.push(Message::user("hello"));
    app.persist_session_snapshot(None).unwrap();
    assert_eq!(resume_hint(&app), hint);

    for unsafe_id in ["-C", "a b", "$(id)"] {
        std::fs::copy(
            &snapshot,
            snapshot.with_file_name(format!("{unsafe_id}.json")),
        )
        .unwrap();
        app.session_id = unsafe_id.to_string();
        assert_eq!(resume_hint(&app), "", "{unsafe_id:?}");
    }

    app.session_id = "a1".to_string();
    app.state_root = user_home.join("my work");
    app.persist_session_snapshot(None).unwrap();
    let quoted = format!("\"{}\"", app.state_root.display());
    assert_eq!(
        resume_hint(&app),
        format!("Resume this session with:\n  reformed -C {quoted} resume a1\n")
    );
    app.state_root = user_home.join("it's");
    app.persist_session_snapshot(None).unwrap();
    assert_eq!(resume_hint(&app), "This session is saved as:\n  a1\n");
}

#[test]
fn the_exit_hint_quotes_only_a_folder_that_every_shell_reads_alike() {
    for folder in [
        r"D:\agent",
        r"C:\Program Files (x86)\a_b-c.d",
        r"C:\Users\RUNNER~1\é",
        "/home/me/my work",
    ] {
        let quoted = Some(format!("\"{folder}\""));
        assert_eq!(quoted_for_any_shell(Path::new(folder)), quoted);
    }
    for folder in [
        r"\\server\share",
        r"D:\",
        "/a/$HOME",
        "/a/`id`",
        "/a/%PATH%",
        "/a/b!c",
        "/a/it's",
        "/a/\"b\"",
        "/a/“b”",
        "/a\nb",
    ] {
        assert_eq!(quoted_for_any_shell(Path::new(folder)), None, "{folder}");
    }
}
