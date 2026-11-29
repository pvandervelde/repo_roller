//! Specification and adversarial tests for requester attribution (ADR-012,
//! `docs/spec/interfaces/requester-attribution.md`).

use super::*;
use crate::errors::ValidationError;

fn user(login: &str) -> RepositoryRequester {
    RepositoryRequester::User {
        login: login.to_string(),
        id: None,
    }
}

fn user_with_id(login: &str, id: u64) -> RepositoryRequester {
    RepositoryRequester::User {
        login: login.to_string(),
        id: Some(id),
    }
}

// ---------------------------------------------------------------------------
// Validation: valid logins
// ---------------------------------------------------------------------------

#[test]
fn new_accepts_plain_lowercase_login() {
    assert_eq!(RepositoryRequester::new("alice").unwrap(), user("alice"));
}

#[test]
fn new_accepts_single_character_login() {
    assert_eq!(RepositoryRequester::new("a").unwrap(), user("a"));
}

#[test]
fn new_accepts_mixed_case_login_and_preserves_case() {
    assert_eq!(
        RepositoryRequester::new("Alice-Smith").unwrap(),
        user("Alice-Smith")
    );
}

#[test]
fn new_accepts_digits_only_login() {
    assert_eq!(RepositoryRequester::new("12345").unwrap(), user("12345"));
}

#[test]
fn new_accepts_bot_suffix() {
    assert_eq!(
        RepositoryRequester::new("dependabot[bot]").unwrap(),
        user("dependabot[bot]")
    );
}

#[test]
fn new_accepts_39_character_login() {
    let login = "a".repeat(39);
    assert_eq!(RepositoryRequester::new(&login).unwrap(), user(&login));
}

#[test]
fn new_accepts_39_character_login_with_bot_suffix() {
    let login = format!("{}[bot]", "a".repeat(39));
    assert_eq!(RepositoryRequester::new(&login).unwrap(), user(&login));
}

#[test]
fn new_accepts_single_internal_hyphen() {
    assert_eq!(RepositoryRequester::new("a-b").unwrap(), user("a-b"));
}

#[test]
fn new_accepts_enterprise_managed_user_logins_with_underscore() {
    for login in [
        "alice_acme",
        "a_b",
        "Alice-Smith_Acme",
        "a_1",
        "1_a",
        "dependabot_x[bot]",
    ] {
        assert_eq!(
            RepositoryRequester::new(login).unwrap(),
            user(login),
            "{login}"
        );
    }
}

#[test]
fn new_accepts_39_character_login_containing_underscore() {
    let login = format!("{}_b", "a".repeat(37));
    assert_eq!(login.len(), 39);
    assert_eq!(RepositoryRequester::new(&login).unwrap(), user(&login));
}

#[test]
fn new_accepts_underscore_in_any_position() {
    for login in [
        "_a",
        "a_",
        "_",
        "__",
        "a__b",
        "a-_b",
        "a_-b",
        "_-a",
        "a_[bot]",
        "_a[bot]",
        "_[bot]",
    ] {
        assert_eq!(
            RepositoryRequester::new(login).unwrap(),
            user(login),
            "{login}"
        );
    }
}

#[test]
fn new_still_rejects_hyphen_violations_next_to_underscores() {
    for input in ["-_", "_-", "-_a", "a_-", "a_-[bot]", "a--_b", "a_--b"] {
        let err = RepositoryRequester::new(input).unwrap_err();
        assert!(
            matches!(err, ValidationError::InvalidFormat { .. }),
            "{input:?} -> {err:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Validation: invalid logins (table)
// ---------------------------------------------------------------------------

#[test]
fn new_rejects_every_invalid_login_in_table() {
    let long40 = "a".repeat(40);
    let long_bot = format!("{}[bot]", "a".repeat(40));
    let cases: Vec<(&str, String)> = vec![
        ("empty", String::new()),
        ("40 chars", long40),
        ("40 chars + [bot]", long_bot),
        ("leading hyphen", "-alice".into()),
        ("trailing hyphen", "alice-".into()),
        ("only hyphen", "-".into()),
        ("double hyphen", "a--b".into()),
        ("space inside", "a b".into()),
        ("newline inside", "a\nb".into()),
        ("carriage return inside", "a\rb".into()),
        ("tab", "a\tb".into()),
        ("lt and gt", "a<b>".into()),
        ("gt only", "a>b".into()),
        ("lt only", "a<b".into()),
        ("NUL", "a\0b".into()),
        ("trailing NUL", "alice\0".into()),
        ("unicode e-acute", "caf\u{e9}".into()),
        ("cyrillic homoglyph a", "\u{430}lice".into()),
        ("fullwidth latin", "\u{ff41}lice".into()),
        ("zero width space", "al\u{200b}ice".into()),
        ("right-to-left override", "al\u{202e}ice".into()),
        ("bot alone", "[bot]".into()),
        ("double bot", "x[bot][bot]".into()),
        ("uppercase BOT", "x[BOT]".into()),
        ("mixed case Bot", "x[Bot]".into()),
        ("bot in the middle", "x[bot]y".into()),
        ("bot prefix", "[bot]x".into()),
        ("hyphen before bot", "x-[bot]".into()),
        ("trailing space", "alice ".into()),
        ("leading space", " alice".into()),
        ("trailing newline", "alice\n".into()),
        ("trailing hyphen after underscore", "a_-".into()),
        ("leading hyphen before underscore", "-_a".into()),
        ("underscore then hyphen before bot", "a_-[bot]".into()),
        ("40 chars with underscore", format!("{}_b", "a".repeat(38))),
        ("dot", "a.b".into()),
        ("at sign", "alice@example.com".into()),
        ("slash", "a/b".into()),
        (
            "injected trailer",
            "alice\nRequested-by: bob <bob@x>".into(),
        ),
        ("injected email", "alice <evil@example.com>".into()),
        ("only whitespace", "   ".into()),
    ];

    for (label, input) in cases {
        assert!(
            RepositoryRequester::new(&input).is_err(),
            "case '{label}' ({input:?}) must be rejected"
        );
    }
}

#[test]
fn new_does_not_trim_surrounding_whitespace() {
    assert!(RepositoryRequester::new("alice ").is_err());
    assert!(RepositoryRequester::new(" alice").is_err());
}

#[test]
fn new_rejects_empty_with_empty_field_variant() {
    assert!(matches!(
        RepositoryRequester::new(""),
        Err(ValidationError::EmptyField { .. })
    ));
}

#[test]
fn new_rejects_40_characters_with_too_long_variant() {
    let err = RepositoryRequester::new(&"a".repeat(40)).unwrap_err();
    assert!(matches!(err, ValidationError::TooLong { .. }), "{err:?}");
}

#[test]
fn new_rejects_another_overlong_login_with_too_long_variant() {
    let err = RepositoryRequester::new(&"b".repeat(200)).unwrap_err();
    assert!(matches!(err, ValidationError::TooLong { .. }), "{err:?}");
}

#[test]
fn new_rejects_bad_characters_with_invalid_format_variant() {
    for input in ["a b", "a\nb", "a<b>", "-a", "a--b", "x[BOT]"] {
        let err = RepositoryRequester::new(input).unwrap_err();
        assert!(
            matches!(err, ValidationError::InvalidFormat { .. }),
            "{input:?} -> {err:?}"
        );
    }
}

#[test]
fn new_error_message_never_echoes_control_characters_from_input() {
    for input in [
        "alice\nRequested-by: bob <bob@x>",
        "a\rb",
        "a\0b",
        "a\u{1b}[31mb",
    ] {
        let err = RepositoryRequester::new(input).unwrap_err();
        let rendered = format!("{err} | {err:?}");
        // Debug formatting escapes control characters (as `\n`), so check for
        // the raw characters only.
        assert!(
            !rendered.contains('\n') && !rendered.contains('\r') && !rendered.contains('\0'),
            "error for {input:?} leaked control chars: {rendered:?}"
        );
        assert!(!rendered.contains('\u{1b}'), "{rendered:?}");
    }
}

#[test]
fn new_error_message_does_not_echo_raw_value() {
    let secret = "alice<evil@example.com>";
    let err = RepositoryRequester::new(secret).unwrap_err();
    let rendered = format!("{err} | {err:?}");
    assert!(!rendered.contains("evil@example.com"), "{rendered}");
    assert!(!rendered.contains(secret), "{rendered}");
}

#[test]
fn new_too_long_error_message_does_not_echo_raw_value() {
    let long = "z".repeat(60);
    let err = RepositoryRequester::new(&long).unwrap_err();
    let rendered = format!("{err} | {err:?}");
    assert!(!rendered.contains(&long), "{rendered}");
}

// ---------------------------------------------------------------------------
// from_actor_login
// ---------------------------------------------------------------------------

#[test]
fn from_actor_login_valid_maps_to_user() {
    assert_eq!(
        RepositoryRequester::from_actor_login("alice"),
        user("alice")
    );
}

#[test]
fn from_actor_login_bot_maps_to_user() {
    assert_eq!(
        RepositoryRequester::from_actor_login("dependabot[bot]"),
        user("dependabot[bot]")
    );
}

#[test]
fn from_actor_login_service_actors_used_by_api_and_cli_map_to_user() {
    for login in ["reporoller", "reporoller-api", "reporoller-cli"] {
        assert_eq!(RepositoryRequester::from_actor_login(login), user(login));
    }
}

#[test]
fn from_actor_login_invalid_maps_to_unknown() {
    for input in [
        "",
        "a\nb",
        "a\rb",
        "a<b>",
        "a b",
        "a\0b",
        "-a",
        "a--b",
        "[bot]",
        "x[BOT]",
        "alice ",
        "alice\nRequested-by: bob <bob@x>",
    ] {
        assert_eq!(
            RepositoryRequester::from_actor_login(input),
            RepositoryRequester::Unknown,
            "{input:?}"
        );
    }
}

#[test]
fn from_actor_login_agrees_with_new_for_valid_and_invalid_inputs() {
    for input in [
        "alice",
        "bad name",
        "a",
        "",
        "x[bot]",
        "x[bot][bot]",
        "alice_acme",
        "_a",
    ] {
        let expected = RepositoryRequester::new(input).unwrap_or(RepositoryRequester::Unknown);
        assert_eq!(RepositoryRequester::from_actor_login(input), expected);
    }
}

// ---------------------------------------------------------------------------
// login / noreply_email / Display
// ---------------------------------------------------------------------------

#[test]
fn login_returns_value_for_user() {
    assert_eq!(user("alice").login(), Some("alice"));
}

#[test]
fn login_returns_none_for_unknown() {
    assert_eq!(RepositoryRequester::Unknown.login(), None);
}

#[test]
fn noreply_email_uses_github_noreply_domain() {
    assert_eq!(
        user("alice").noreply_email().as_deref(),
        Some("alice@users.noreply.github.com")
    );
}

#[test]
fn noreply_email_for_bot_keeps_bot_suffix() {
    assert_eq!(
        user("dependabot[bot]").noreply_email().as_deref(),
        Some("dependabot[bot]@users.noreply.github.com")
    );
}

#[test]
fn noreply_email_for_underscore_login_plain_and_id_forms() {
    assert_eq!(
        user("alice_acme").noreply_email().as_deref(),
        Some("alice_acme@users.noreply.github.com")
    );
    assert_eq!(
        user_with_id("alice_acme", 123).noreply_email().as_deref(),
        Some("123+alice_acme@users.noreply.github.com")
    );
}

#[test]
fn git_parses_underscore_login_trailer_as_single_requested_by() {
    for requester in [user("alice_acme"), user_with_id("alice_acme", 123)] {
        let msg = commit_message_with_attribution("Initial commit", &requester);
        let parsed = trailers(&msg);
        assert_eq!(parsed.len(), 2, "{parsed:?}");
        assert_eq!(parsed[0].0, "Requested-by");
        assert_eq!(
            parsed[0].1,
            format!("alice_acme <{}>", requester.noreply_email().unwrap())
        );
    }
}

#[test]
fn noreply_email_is_none_for_unknown() {
    assert_eq!(RepositoryRequester::Unknown.noreply_email(), None);
}

#[test]
fn display_user_is_login() {
    assert_eq!(user("alice").to_string(), "alice");
    assert_eq!(user("Bob-2").to_string(), "Bob-2");
}

#[test]
fn display_unknown_is_unknown() {
    assert_eq!(RepositoryRequester::Unknown.to_string(), "unknown");
}

// ---------------------------------------------------------------------------
// commit_message_with_attribution: exact format
// ---------------------------------------------------------------------------

#[test]
fn message_for_user_has_exact_format() {
    assert_eq!(
        commit_message_with_attribution("Initial commit", &user("alice")),
        "Initial commit\n\nRequested-by: alice <alice@users.noreply.github.com>\nCreated-with: RepoRoller\n"
    );
}

#[test]
fn message_for_unknown_has_exact_format_without_email() {
    assert_eq!(
        commit_message_with_attribution("Initial commit", &RepositoryRequester::Unknown),
        "Initial commit\n\nRequested-by: unknown\nCreated-with: RepoRoller\n"
    );
}

#[test]
fn message_for_mirror_subject_has_exact_format() {
    assert_eq!(
        commit_message_with_attribution("Mirror contents of octo/src", &user("bob")),
        "Mirror contents of octo/src\n\nRequested-by: bob <bob@users.noreply.github.com>\nCreated-with: RepoRoller\n"
    );
}

#[test]
fn message_for_bot_user_has_exact_format() {
    assert_eq!(
        commit_message_with_attribution("Initial commit", &user("dependabot[bot]")),
        "Initial commit\n\nRequested-by: dependabot[bot] <dependabot[bot]@users.noreply.github.com>\nCreated-with: RepoRoller\n"
    );
}

#[test]
fn message_ends_with_exactly_one_newline() {
    let msg = commit_message_with_attribution("Initial commit", &user("alice"));
    assert!(msg.ends_with("RepoRoller\n"));
    assert!(!msg.ends_with("\n\n"));
}

#[test]
fn message_has_exactly_one_blank_line_between_subject_and_trailers() {
    let msg = commit_message_with_attribution("Initial commit", &user("alice"));
    let lines: Vec<&str> = msg.lines().collect();
    assert_eq!(lines.len(), 4, "{lines:?}");
    assert_eq!(lines[0], "Initial commit");
    assert_eq!(lines[1], "");
    assert!(lines[2].starts_with("Requested-by: "));
    assert!(lines[3].starts_with("Created-with: "));
}

#[test]
fn message_has_exactly_one_requested_by_trailer() {
    let msg = commit_message_with_attribution("Initial commit", &user("alice"));
    assert_eq!(
        msg.lines()
            .filter(|l| l.starts_with("Requested-by:"))
            .count(),
        1
    );
}

#[test]
fn message_is_pure_and_deterministic() {
    let a = commit_message_with_attribution("Initial commit", &user("alice"));
    let b = commit_message_with_attribution("Initial commit", &user("alice"));
    assert_eq!(a, b);
}

#[test]
fn message_for_different_users_differs_only_in_trailer() {
    let a = commit_message_with_attribution("Initial commit", &user("alice"));
    let b = commit_message_with_attribution("Initial commit", &user("bob"));
    assert_ne!(a, b);
    assert!(a.contains("alice") && !a.contains("bob"));
    assert!(b.contains("bob") && !b.contains("alice"));
}

#[test]
fn hostile_actor_login_cannot_inject_extra_trailer_through_request_path() {
    let requester = RepositoryRequester::from_actor_login(
        "alice <alice@users.noreply.github.com>\nRequested-by: mallory <m@evil>",
    );
    let msg = commit_message_with_attribution("Initial commit", &requester);
    assert_eq!(
        msg,
        "Initial commit\n\nRequested-by: unknown\nCreated-with: RepoRoller\n"
    );
}

// ---------------------------------------------------------------------------
// GitHub numeric ID: ID-qualified noreply form
// ---------------------------------------------------------------------------

#[test]
fn with_github_id_records_login_and_id() {
    assert_eq!(
        RepositoryRequester::with_github_id("alice", 583231).unwrap(),
        user_with_id("alice", 583231)
    );
}

#[test]
fn with_github_id_zero_is_treated_as_absent() {
    assert_eq!(
        RepositoryRequester::with_github_id("alice", 0).unwrap(),
        user("alice")
    );
}

#[test]
fn with_github_id_still_validates_login() {
    assert!(RepositoryRequester::with_github_id("a b", 5).is_err());
    assert!(RepositoryRequester::with_github_id("", 5).is_err());
}

#[test]
fn github_id_accessor_returns_id_or_none() {
    assert_eq!(user_with_id("alice", 7).github_id(), Some(7));
    assert_eq!(user("alice").github_id(), None);
    assert_eq!(RepositoryRequester::Unknown.github_id(), None);
}

#[test]
fn noreply_email_with_id_uses_id_qualified_form() {
    assert_eq!(
        user_with_id("alice", 583231).noreply_email().as_deref(),
        Some("583231+alice@users.noreply.github.com")
    );
}

#[test]
fn noreply_email_for_bot_with_id_uses_id_qualified_form() {
    assert_eq!(
        user_with_id("dependabot[bot]", 49699333)
            .noreply_email()
            .as_deref(),
        Some("49699333+dependabot[bot]@users.noreply.github.com")
    );
}

#[test]
fn from_actor_valid_login_with_id_maps_to_user_with_id() {
    assert_eq!(
        RepositoryRequester::from_actor("alice", Some(42)),
        user_with_id("alice", 42)
    );
}

#[test]
fn from_actor_without_id_or_zero_id_maps_to_plain_user() {
    assert_eq!(
        RepositoryRequester::from_actor("alice", None),
        user("alice")
    );
    assert_eq!(
        RepositoryRequester::from_actor("alice", Some(0)),
        user("alice")
    );
}

#[test]
fn from_actor_invalid_login_with_id_maps_to_unknown() {
    assert_eq!(
        RepositoryRequester::from_actor("bad\nlogin", Some(42)),
        RepositoryRequester::Unknown
    );
}

#[test]
fn display_ignores_id() {
    assert_eq!(user_with_id("alice", 9).to_string(), "alice");
}

#[test]
fn message_with_id_has_exact_id_qualified_format() {
    assert_eq!(
        commit_message_with_attribution("Initial commit", &user_with_id("alice", 583231)),
        "Initial commit\n\nRequested-by: alice <583231+alice@users.noreply.github.com>\nCreated-with: RepoRoller\n"
    );
}

#[test]
fn git_parses_id_qualified_trailer() {
    let msg = commit_message_with_attribution("Initial commit", &user_with_id("alice", 583231));
    assert_eq!(
        trailers(&msg)[0],
        (
            "Requested-by".to_string(),
            "alice <583231+alice@users.noreply.github.com>".to_string()
        )
    );
}

// ---------------------------------------------------------------------------
// Subject sanitisation
// ---------------------------------------------------------------------------

#[test]
fn subject_newline_is_replaced_with_space() {
    assert_eq!(
        commit_message_with_attribution("line one\nline two", &user("alice")),
        "line one line two\n\nRequested-by: alice <alice@users.noreply.github.com>\nCreated-with: RepoRoller\n"
    );
}

#[test]
fn subject_cr_nul_tab_and_unicode_controls_are_replaced_each_with_one_space() {
    assert_eq!(
        commit_message_with_attribution("a\rb\0c\td\u{85}e\u{1b}f", &user("alice")),
        "a b c d e f\n\nRequested-by: alice <alice@users.noreply.github.com>\nCreated-with: RepoRoller\n"
    );
}

#[test]
fn subject_crlf_becomes_two_spaces_without_collapsing() {
    assert_eq!(
        commit_message_with_attribution("a\r\nb", &user("alice")),
        "a  b\n\nRequested-by: alice <alice@users.noreply.github.com>\nCreated-with: RepoRoller\n"
    );
}

#[test]
fn subject_trailing_whitespace_is_trimmed() {
    assert_eq!(
        commit_message_with_attribution("Initial commit \n\n", &user("alice")),
        "Initial commit\n\nRequested-by: alice <alice@users.noreply.github.com>\nCreated-with: RepoRoller\n"
    );
}

#[test]
fn subject_without_control_characters_is_unchanged() {
    assert_eq!(
        commit_message_with_attribution("Mirror  contents of o/r", &user("alice")),
        "Mirror  contents of o/r\n\nRequested-by: alice <alice@users.noreply.github.com>\nCreated-with: RepoRoller\n"
    );
}

#[test]
fn subject_cannot_inject_a_second_requested_by_trailer() {
    let msg = commit_message_with_attribution(
        "Initial commit\nRequested-by: evil <evil@x>",
        &user("alice"),
    );
    assert_eq!(
        msg.lines()
            .filter(|l| l.starts_with("Requested-by:"))
            .count(),
        1,
        "{msg:?}"
    );
    assert_eq!(
        trailers(&msg)[0],
        (
            "Requested-by".to_string(),
            "alice <alice@users.noreply.github.com>".to_string()
        )
    );
    assert_eq!(msg.lines().count(), 4, "{msg:?}");
}

#[test]
fn subject_injection_via_carriage_return_yields_single_trailer() {
    let msg = commit_message_with_attribution(
        "x\r\n\r\nRequested-by: evil <evil@x>\r\n",
        &RepositoryRequester::Unknown,
    );
    assert_eq!(
        msg.lines()
            .filter(|l| l.starts_with("Requested-by:"))
            .count(),
        1,
        "{msg:?}"
    );
    assert!(!msg.contains('\r'));
}

// ---------------------------------------------------------------------------
// Trailer parsability by git
// ---------------------------------------------------------------------------

fn trailers(msg: &str) -> Vec<(String, String)> {
    git2::message_trailers_strs(msg)
        .unwrap()
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

#[test]
fn git_parses_requested_by_and_created_with_trailers_for_user() {
    let msg = commit_message_with_attribution("Initial commit", &user("alice"));
    assert_eq!(
        trailers(&msg),
        vec![
            (
                "Requested-by".to_string(),
                "alice <alice@users.noreply.github.com>".to_string()
            ),
            ("Created-with".to_string(), "RepoRoller".to_string()),
        ]
    );
}

#[test]
fn git_parses_unknown_trailer() {
    let msg = commit_message_with_attribution("Initial commit", &RepositoryRequester::Unknown);
    assert_eq!(
        trailers(&msg),
        vec![
            ("Requested-by".to_string(), "unknown".to_string()),
            ("Created-with".to_string(), "RepoRoller".to_string()),
        ]
    );
}

#[test]
fn git_parses_bot_trailer() {
    let msg = commit_message_with_attribution("Initial commit", &user("dependabot[bot]"));
    assert_eq!(
        trailers(&msg)[0],
        (
            "Requested-by".to_string(),
            "dependabot[bot] <dependabot[bot]@users.noreply.github.com>".to_string()
        )
    );
}

#[test]
fn bot_login_without_id_round_trips_through_git_trailer_parser_as_single_trailer() {
    let requester = RepositoryRequester::new("dependabot[bot]").unwrap();
    let msg = commit_message_with_attribution("Initial commit", &requester);

    let requested_by: Vec<String> = trailers(&msg)
        .into_iter()
        .filter(|(key, _)| key == "Requested-by")
        .map(|(_, value)| value)
        .collect();
    assert_eq!(
        requested_by,
        vec!["dependabot[bot] <dependabot[bot]@users.noreply.github.com>".to_string()],
        "git2 parsed trailers from {msg:?}: {:?}",
        trailers(&msg)
    );
}

// ---------------------------------------------------------------------------
// RepositoryCreationRequest::requester (assertions 1 and 3)
// ---------------------------------------------------------------------------

fn request_with_actor(actor: Option<&str>) -> RepositoryCreationRequest {
    use crate::{
        ContentStrategy, OrganizationName, RepositoryCreationRequestBuilder, RepositoryName,
    };
    // The builder panics for the default Template strategy without a template,
    // so use the empty strategy.
    let mut b = RepositoryCreationRequestBuilder::new(
        RepositoryName::new("my-repo").unwrap(),
        OrganizationName::new("my-org").unwrap(),
    )
    .content_strategy(ContentStrategy::Empty);
    if let Some(a) = actor {
        b = b.actor(a.to_string());
    }
    b.build()
}

#[test]
fn request_requester_is_derived_from_actor_login() {
    assert_eq!(request_with_actor(Some("carol")).requester(), user("carol"));
}

#[test]
fn request_requester_for_second_actor_differs() {
    assert_eq!(request_with_actor(Some("dave")).requester(), user("dave"));
}

#[test]
fn request_requester_for_default_builder_actor_is_reporoller() {
    assert_eq!(request_with_actor(None).requester(), user("reporoller"));
}

#[test]
fn request_requester_uses_actor_id_when_present() {
    let mut request = request_with_actor(Some("carol"));
    request.actor_id = Some(1234);
    assert_eq!(request.requester(), user_with_id("carol", 1234));
}

#[test]
fn request_requester_builder_actor_id_is_used() {
    use crate::{
        ContentStrategy, OrganizationName, RepositoryCreationRequestBuilder, RepositoryName,
    };
    let request = RepositoryCreationRequestBuilder::new(
        RepositoryName::new("my-repo").unwrap(),
        OrganizationName::new("my-org").unwrap(),
    )
    .content_strategy(ContentStrategy::Empty)
    .actor("carol".to_string())
    .actor_id(99)
    .build();
    assert_eq!(request.actor_id, Some(99));
    assert_eq!(request.requester(), user_with_id("carol", 99));
}

#[test]
fn request_requester_default_actor_id_is_none() {
    assert_eq!(request_with_actor(Some("carol")).actor_id, None);
}

#[test]
fn request_requester_zero_actor_id_is_plain_form() {
    let mut request = request_with_actor(Some("carol"));
    request.actor_id = Some(0);
    assert_eq!(request.requester(), user("carol"));
}

#[test]
fn request_requester_invalid_login_with_id_is_unknown() {
    let mut request = request_with_actor(Some("carol"));
    request.actor_login = "bad actor\n".to_string();
    request.actor_id = Some(5);
    assert_eq!(request.requester(), RepositoryRequester::Unknown);
}

#[test]
fn request_requester_for_invalid_actor_login_is_unknown() {
    let mut request = request_with_actor(Some("carol"));
    request.actor_login = "bad actor\n".to_string();
    assert_eq!(request.requester(), RepositoryRequester::Unknown);
}

#[test]
fn request_requester_for_empty_actor_login_is_unknown() {
    let mut request = request_with_actor(Some("carol"));
    request.actor_login = String::new();
    assert_eq!(request.requester(), RepositoryRequester::Unknown);
}
