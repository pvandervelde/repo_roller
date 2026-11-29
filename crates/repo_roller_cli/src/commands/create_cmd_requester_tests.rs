//! Tests for CLI requester resolution (ADR-012, assertion 5).
//!
//! Precedence: `--requested-by` > `GITHUB_ACTOR` > `reporoller-cli`.
//! Resolution is a pure function over `Option<&str>` values so the tests never
//! mutate the process environment.

use super::*;
use crate::errors::Error;
use repo_roller_core::{
    RepoRollerResult, RepositoryCreationRequest, RepositoryCreationResult, RepositoryRequester,
    Timestamp,
};
use std::sync::{Arc, Mutex};

// ---------------------------------------------------------------------------
// resolve_requested_by: precedence
// ---------------------------------------------------------------------------

#[test]
fn flag_wins_over_env_and_default() {
    assert_eq!(
        resolve_requested_by(Some("alice"), Some("bob")).unwrap(),
        "alice"
    );
}

#[test]
fn flag_wins_when_env_is_absent() {
    assert_eq!(resolve_requested_by(Some("alice"), None).unwrap(), "alice");
}

#[test]
fn env_used_when_flag_absent() {
    assert_eq!(resolve_requested_by(None, Some("bob")).unwrap(), "bob");
}

#[test]
fn default_is_reporoller_cli_when_both_absent() {
    assert_eq!(resolve_requested_by(None, None).unwrap(), "reporoller-cli");
}

#[test]
fn bot_login_is_accepted_from_env() {
    assert_eq!(
        resolve_requested_by(None, Some("dependabot[bot]")).unwrap(),
        "dependabot[bot]"
    );
}

// ---------------------------------------------------------------------------
// resolve_requested_by: validation at the CLI edge
// ---------------------------------------------------------------------------

#[test]
fn invalid_flag_is_invalid_arguments() {
    for bad in [
        "",
        "a b",
        "a\nb",
        "a<b>",
        "-a",
        "a--b",
        "[bot]",
        "x[BOT]",
        "alice ",
        &"a".repeat(40),
    ] {
        let result = resolve_requested_by(Some(bad), None);
        assert!(
            matches!(result, Err(Error::InvalidArguments(_))),
            "flag {bad:?} -> {result:?}"
        );
    }
}

#[test]
fn invalid_flag_is_not_silently_replaced_by_valid_env() {
    let result = resolve_requested_by(Some("bad name"), Some("bob"));
    assert!(
        matches!(result, Err(Error::InvalidArguments(_))),
        "{result:?}"
    );
}

#[test]
fn invalid_flag_is_not_silently_replaced_by_default() {
    let result = resolve_requested_by(Some("a\nRequested-by: x"), None);
    assert!(
        matches!(result, Err(Error::InvalidArguments(_))),
        "{result:?}"
    );
}

#[test]
fn invalid_env_value_falls_back_to_default_instead_of_failing() {
    for bad in [
        "not a login",
        "a\nRequested-by: x",
        "a<b>",
        "-a",
        "a--b",
        &"a".repeat(40),
    ] {
        assert_eq!(
            resolve_requested_by(None, Some(bad)).unwrap(),
            "reporoller-cli",
            "env {bad:?}"
        );
    }
}

#[test]
fn invalid_flag_still_errors_when_env_is_valid() {
    let result = resolve_requested_by(Some("not a login"), Some("bob"));
    assert!(
        matches!(result, Err(Error::InvalidArguments(_))),
        "{result:?}"
    );
}

#[test]
fn valid_flag_is_used_even_when_env_is_invalid() {
    assert_eq!(
        resolve_requested_by(Some("alice"), Some("not a login")).unwrap(),
        "alice"
    );
}

#[test]
fn underscore_logins_are_accepted_from_flag_and_env() {
    assert_eq!(
        resolve_requested_by(Some("_alice_"), None).unwrap(),
        "_alice_"
    );
    assert_eq!(
        resolve_requested_by(None, Some("alice_acme")).unwrap(),
        "alice_acme"
    );
}

#[test]
fn invalid_argument_message_does_not_echo_control_characters() {
    let err = resolve_requested_by(Some("a\nRequested-by: bob <b@x>\r\0"), None).unwrap_err();
    let rendered = format!("{err} | {err:?}");
    assert!(
        !rendered.contains('\n') && !rendered.contains('\r') && !rendered.contains('\0'),
        "{rendered:?}"
    );
}

#[test]
fn resolved_value_always_validates_as_repository_requester() {
    for (flag, env) in [
        (Some("alice"), None),
        (None, Some("bob")),
        (None, None),
        (Some("Carol-1"), Some("ignored")),
    ] {
        let login = resolve_requested_by(flag, env).unwrap();
        assert!(RepositoryRequester::new(&login).is_ok(), "{login}");
    }
}

// ---------------------------------------------------------------------------
// handle_create_command: request carries the resolved actor
// ---------------------------------------------------------------------------

fn ask(_prompt: &str) -> Result<String, Error> {
    Ok("unused".to_string())
}

fn capture_creator(
    log: Arc<Mutex<Vec<RepositoryCreationRequest>>>,
) -> impl Fn(
    RepositoryCreationRequest,
) -> std::pin::Pin<
    Box<dyn std::future::Future<Output = RepoRollerResult<RepositoryCreationResult>> + Send>,
> + Send
       + Sync {
    move |req| {
        let log = log.clone();
        Box::pin(async move {
            log.lock().unwrap().push(req);
            Ok(RepositoryCreationResult {
                repository_url: "https://github.com/o/r".to_string(),
                repository_id: "id".to_string(),
                created_at: Timestamp::now(),
                default_branch: "main".to_string(),
            })
        })
    }
}

async fn run_with_requested_by(
    requested_by: Option<&str>,
) -> (
    Result<RepositoryCreationResult, Error>,
    Vec<RepositoryCreationRequest>,
) {
    let log = Arc::new(Mutex::new(Vec::new()));
    let name = Some("my-repo".to_string());
    let owner = Some("my-org".to_string());
    let options = CreateCommandOptions::new(
        &None,
        &name,
        &owner,
        &None,
        true,
        false,
        false,
        &[],
        &[],
        &None,
        &None,
        false,
    )
    .with_requested_by(requested_by);
    let result = handle_create_command(options, ask, capture_creator(log.clone())).await;
    let captured = log.lock().unwrap().clone();
    (result, captured)
}

#[tokio::test]
async fn built_request_actor_login_is_the_requested_by_flag() {
    let (result, captured) = run_with_requested_by(Some("alice")).await;
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(captured.len(), 1);
    assert_eq!(captured[0].actor_login, "alice");
}

#[tokio::test]
async fn built_request_requester_matches_the_requested_by_flag() {
    let (_, captured) = run_with_requested_by(Some("Bob-2")).await;
    assert_eq!(captured[0].requester().login(), Some("Bob-2"));
}

#[tokio::test]
async fn invalid_requested_by_fails_with_invalid_arguments_and_creates_nothing() {
    let (result, captured) = run_with_requested_by(Some("bad actor\n")).await;
    assert!(
        matches!(result, Err(Error::InvalidArguments(_))),
        "{result:?}"
    );
    assert!(
        captured.is_empty(),
        "repository creation must not be attempted"
    );
}

#[tokio::test]
async fn empty_requested_by_flag_fails_with_invalid_arguments() {
    let (result, captured) = run_with_requested_by(Some("")).await;
    assert!(
        matches!(result, Err(Error::InvalidArguments(_))),
        "{result:?}"
    );
    assert!(captured.is_empty());
}

#[tokio::test]
async fn requested_by_flag_is_independent_between_invocations() {
    let (_, first) = run_with_requested_by(Some("alice")).await;
    let (_, second) = run_with_requested_by(Some("bob")).await;
    assert_eq!(first[0].actor_login, "alice");
    assert_eq!(second[0].actor_login, "bob");
}

// ---------------------------------------------------------------------------
// clap surface
// ---------------------------------------------------------------------------

#[test]
fn create_args_accepts_requested_by_flag() {
    use clap::Parser;

    #[derive(Parser, Debug)]
    struct Wrapper {
        #[command(flatten)]
        args: CreateArgs,
    }

    let parsed = Wrapper::try_parse_from(["x", "--requested-by", "alice", "--empty"]).unwrap();
    assert_eq!(parsed.args.requested_by.as_deref(), Some("alice"));
}

#[test]
fn create_args_requested_by_defaults_to_none() {
    use clap::Parser;

    #[derive(Parser, Debug)]
    struct Wrapper {
        #[command(flatten)]
        args: CreateArgs,
    }

    let parsed = Wrapper::try_parse_from(["x", "--empty"]).unwrap();
    assert_eq!(parsed.args.requested_by, None);
}
