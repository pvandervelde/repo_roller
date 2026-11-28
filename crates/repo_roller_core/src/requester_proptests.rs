//! Property tests for requester attribution (ADR-012).

use super::*;
use proptest::prelude::*;

fn is_valid_login(s: &str) -> bool {
    let body = s.strip_suffix("[bot]").unwrap_or(s);
    !body.is_empty()
        && body.len() <= 39
        && body.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        && !body.starts_with('-')
        && !body.ends_with('-')
        && !body.contains("--")
}

proptest! {
    /// For ANY input string the message has exactly one Requested-by line,
    /// at most one `<`/`>` pair, and the fixed 4-line layout.
    #[test]
    fn arbitrary_actor_login_yields_well_formed_message(input in any::<String>()) {
        let requester = RepositoryRequester::from_actor_login(&input);
        let msg = commit_message_with_attribution("Initial commit", &requester);

        let lines: Vec<&str> = msg.split('\n').collect();
        // 4 content lines + empty element after the trailing newline
        prop_assert_eq!(lines.len(), 5, "{:?}", msg);
        prop_assert_eq!(lines[4], "");
        prop_assert_eq!(lines[0], "Initial commit");
        prop_assert_eq!(lines[1], "");
        prop_assert_eq!(lines[3], "Created-with: RepoRoller");
        prop_assert_eq!(
            msg.lines().filter(|l| l.starts_with("Requested-by:")).count(),
            1
        );
        prop_assert!(lines[2].starts_with("Requested-by: "));
        prop_assert!(msg.matches('<').count() <= 1, "{:?}", msg);
        prop_assert!(msg.matches('>').count() <= 1, "{:?}", msg);
        prop_assert!(!msg.contains('\r') && !msg.contains('\0'));
        prop_assert!(msg.ends_with('\n') && !msg.ends_with("\n\n"));
    }

    /// Hostile text including control characters and newlines never adds lines.
    #[test]
    fn arbitrary_hostile_text_never_adds_lines(input in "[\\x00-\\x7f\\u{80}-\\u{2fff}]{0,80}") {
        let requester = RepositoryRequester::from_actor_login(&input);
        let msg = commit_message_with_attribution("Initial commit", &requester);
        prop_assert_eq!(msg.lines().count(), 4, "{:?}", msg);
    }

    /// new() accepts exactly the specified whitelist.
    #[test]
    fn new_accepts_iff_login_matches_whitelist(input in "[A-Za-z0-9\\-\\[\\]bot <>\\n]{0,45}") {
        prop_assert_eq!(RepositoryRequester::new(&input).is_ok(), is_valid_login(&input));
    }

    /// Valid logins round-trip through new/login/Display and the e-mail is derived from them.
    #[test]
    fn valid_login_roundtrips(login in "[A-Za-z0-9]([A-Za-z0-9]|-[A-Za-z0-9]){0,15}") {
        let requester = RepositoryRequester::new(&login).unwrap();
        prop_assert_eq!(requester.login(), Some(login.as_str()));
        prop_assert_eq!(requester.to_string(), login.clone());
        let expected_email = format!("{login}@users.noreply.github.com");
        prop_assert_eq!(requester.noreply_email(), Some(expected_email.clone()));
        let msg = commit_message_with_attribution("Initial commit", &requester);
        let expected_line = format!("Requested-by: {login} <{expected_email}>");
        prop_assert!(msg.lines().any(|l| l == expected_line));
    }

    /// Error messages never echo control characters from the input.
    #[test]
    fn error_messages_do_not_contain_control_chars(input in any::<String>()) {
        if let Err(e) = RepositoryRequester::new(&input) {
            let rendered = format!("{e} | {e:?}");
            let has_ctrl = rendered.chars().any(|c| c.is_control());
            prop_assert!(!has_ctrl, "control char leaked: {:?}", rendered);
        }
    }

    /// Construction never panics on arbitrary input.
    #[test]
    fn construction_never_panics(input in any::<String>()) {
        let _ = RepositoryRequester::new(&input);
        let _ = RepositoryRequester::from_actor_login(&input);
    }
}
