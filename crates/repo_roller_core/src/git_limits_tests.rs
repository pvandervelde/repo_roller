//! Tests for git transfer limits (issue #347, threat T5.1).
//!
//! Pure decision logic plus local `file://` behavioural tests (no network).

use super::*;
use std::time::Duration;

const TOKEN: &str = "ghs_super_secret_token_value";

fn limits(secs: u64, bytes: u64) -> GitTransferLimits {
    GitTransferLimits {
        timeout: Duration::from_secs(secs),
        max_transfer_bytes: bytes,
    }
}

// ---------- defaults ----------

#[test]
fn default_timeout_is_ten_minutes() {
    assert_eq!(
        GitTransferLimits::default().timeout,
        Duration::from_secs(600)
    );
}

#[test]
fn default_max_transfer_is_two_gib() {
    assert_eq!(
        GitTransferLimits::default().max_transfer_bytes,
        2 * 1024 * 1024 * 1024
    );
}

// ---------- pure evaluate: boundaries ----------

#[test]
fn evaluate_allows_progress_well_under_both_limits() {
    assert_eq!(limits(60, 1000).evaluate(Duration::from_secs(1), 10), None);
}

#[test]
fn evaluate_allows_zero_elapsed_zero_bytes() {
    assert_eq!(limits(60, 1000).evaluate(Duration::ZERO, 0), None);
}

#[test]
fn evaluate_allows_bytes_exactly_at_cap() {
    assert_eq!(
        limits(60, 1000).evaluate(Duration::from_secs(1), 1000),
        None
    );
}

#[test]
fn evaluate_rejects_bytes_one_over_cap() {
    assert_eq!(
        limits(60, 1000).evaluate(Duration::from_secs(1), 1001),
        Some(TransferLimitViolation::SizeExceeded { limit: 1000 })
    );
}

#[test]
fn evaluate_allows_bytes_one_under_cap() {
    assert_eq!(limits(60, 1000).evaluate(Duration::from_secs(1), 999), None);
}

#[test]
fn evaluate_allows_elapsed_just_under_timeout() {
    assert_eq!(
        limits(60, 1000).evaluate(Duration::from_millis(59_999), 10),
        None
    );
}

#[test]
fn evaluate_rejects_elapsed_exactly_at_timeout() {
    assert_eq!(
        limits(60, 1000).evaluate(Duration::from_secs(60), 10),
        Some(TransferLimitViolation::Timeout {
            limit: Duration::from_secs(60)
        })
    );
}

#[test]
fn evaluate_rejects_elapsed_past_timeout() {
    assert_eq!(
        limits(60, 1000).evaluate(Duration::from_secs(61), 10),
        Some(TransferLimitViolation::Timeout {
            limit: Duration::from_secs(60)
        })
    );
}

#[test]
fn evaluate_zero_timeout_rejects_immediately() {
    assert_eq!(
        limits(0, 1000).evaluate(Duration::ZERO, 0),
        Some(TransferLimitViolation::Timeout {
            limit: Duration::ZERO
        })
    );
}

#[test]
fn evaluate_zero_byte_cap_allows_zero_bytes() {
    assert_eq!(limits(60, 0).evaluate(Duration::ZERO, 0), None);
}

#[test]
fn evaluate_zero_byte_cap_rejects_one_byte() {
    assert_eq!(
        limits(60, 0).evaluate(Duration::ZERO, 1),
        Some(TransferLimitViolation::SizeExceeded { limit: 0 })
    );
}

#[test]
fn evaluate_reports_timeout_when_both_limits_exceeded() {
    assert_eq!(
        limits(60, 1000).evaluate(Duration::from_secs(120), 5000),
        Some(TransferLimitViolation::Timeout {
            limit: Duration::from_secs(60)
        })
    );
}

#[test]
fn evaluate_handles_u64_max_bytes_without_overflow() {
    assert_eq!(
        limits(60, u64::MAX).evaluate(Duration::from_secs(1), u64::MAX),
        None
    );
}

// ---------- reasons ----------

#[test]
fn timeout_reason_mentions_timeout_and_the_limit() {
    let r = TransferLimitViolation::Timeout {
        limit: Duration::from_secs(90),
    }
    .reason()
    .to_lowercase();
    assert!(r.contains("timeout"), "reason was: {r}");
    assert!(r.contains("90"), "reason should name the limit: {r}");
}

#[test]
fn size_reason_mentions_size_limit_and_the_cap() {
    let r = TransferLimitViolation::SizeExceeded { limit: 4096 }
        .reason()
        .to_lowercase();
    assert!(r.contains("size limit"), "reason was: {r}");
    assert!(r.contains("4096"), "reason should name the cap: {r}");
}

#[test]
fn timeout_reason_does_not_claim_size_limit() {
    let r = TransferLimitViolation::Timeout {
        limit: Duration::from_secs(1),
    }
    .reason()
    .to_lowercase();
    assert!(
        !r.is_empty() && !r.contains("size limit"),
        "reason was: {r}"
    );
}

#[test]
fn size_reason_does_not_claim_timeout() {
    let r = TransferLimitViolation::SizeExceeded { limit: 1 }
        .reason()
        .to_lowercase();
    assert!(!r.is_empty() && !r.contains("timeout"), "reason was: {r}");
}

// ---------- checker ----------

#[test]
fn checker_ok_when_under_both_limits() {
    let c = TransferLimitChecker::new(limits(3600, 1000));
    assert_eq!(c.check(10), Ok(()));
}

#[test]
fn checker_rejects_bytes_over_cap() {
    let c = TransferLimitChecker::new(limits(3600, 1000));
    assert_eq!(
        c.check(1001),
        Err(TransferLimitViolation::SizeExceeded { limit: 1000 })
    );
}

#[test]
fn checker_accepts_bytes_at_cap() {
    let c = TransferLimitChecker::new(limits(3600, 1000));
    assert_eq!(c.check(1000), Ok(()));
}

#[test]
fn checker_zero_timeout_rejects_immediately() {
    let c = TransferLimitChecker::new(limits(0, 1000));
    assert!(matches!(
        c.check(0),
        Err(TransferLimitViolation::Timeout { .. })
    ));
}

#[test]
fn checker_times_out_after_real_time_passes() {
    let c = TransferLimitChecker::new(GitTransferLimits {
        timeout: Duration::from_millis(30),
        max_transfer_bytes: 1000,
    });
    assert_eq!(c.check(0), Ok(()));
    std::thread::sleep(Duration::from_millis(80));
    assert!(matches!(
        c.check(0),
        Err(TransferLimitViolation::Timeout { .. })
    ));
}

// ---------- local file:// behavioural tests ----------

/// Deterministic incompressible bytes so the packfile is large.
fn noise(len: usize) -> Vec<u8> {
    let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 24) as u8
        })
        .collect()
}

/// Non-bare repo with one commit on `main` holding `payload_len` noise bytes.
fn source_repo(payload_len: usize) -> TempDir {
    let dir = TempDir::new().unwrap();
    let repo = git2::Repository::init(dir.path()).unwrap();
    std::fs::write(dir.path().join("payload.bin"), noise(payload_len)).unwrap();
    std::fs::write(dir.path().join("README.md"), "hello").unwrap();
    let mut index = repo.index().unwrap();
    index
        .add_all(["*"].iter(), git2::IndexAddOption::DEFAULT, None)
        .unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = git2::Signature::now("t", "t@example.com").unwrap();
    repo.commit(Some("refs/heads/main"), &sig, &sig, "init", &tree, &[])
        .unwrap();
    repo.set_head("refs/heads/main").unwrap();
    dir
}

fn file_url(dir: &TempDir) -> url::Url {
    url::Url::from_file_path(dir.path()).unwrap()
}

fn generous() -> GitTransferLimits {
    limits(300, 1024 * 1024 * 1024)
}

fn expect_git_err<T: std::fmt::Debug>(r: Result<T, SystemError>) -> (String, String) {
    match r {
        Err(SystemError::GitOperation { operation, reason }) => (operation, reason),
        other => panic!("expected SystemError::GitOperation, got {other:?}"),
    }
}

const BIG: usize = 256 * 1024;

#[test]
fn mirror_clone_under_limits_succeeds_and_reports_default_branch() {
    let src = source_repo(BIG);
    let (dir, branch) = mirror_clone_with_limits(file_url(&src), TOKEN, generous()).unwrap();
    assert_eq!(branch, "main");
    assert!(git2::Repository::open(dir.path()).unwrap().is_bare());
}

#[test]
fn mirror_clone_over_size_cap_aborts_with_size_limit_error() {
    let src = source_repo(BIG);
    let (op, reason) = expect_git_err(mirror_clone_with_limits(
        file_url(&src),
        TOKEN,
        limits(300, 1024),
    ));
    assert!(op.to_lowercase().contains("mirror-clone"), "op: {op}");
    assert!(
        reason.to_lowercase().contains("size limit"),
        "reason: {reason}"
    );
}

#[test]
fn mirror_clone_zero_timeout_aborts_with_timeout_error() {
    let src = source_repo(BIG);
    let (_op, reason) = expect_git_err(mirror_clone_with_limits(
        file_url(&src),
        TOKEN,
        limits(0, u64::MAX),
    ));
    assert!(
        reason.to_lowercase().contains("timeout"),
        "reason: {reason}"
    );
}

#[test]
fn mirror_clone_abort_error_does_not_leak_token() {
    let src = source_repo(BIG);
    let (op, reason) = expect_git_err(mirror_clone_with_limits(
        file_url(&src),
        TOKEN,
        limits(300, 1024),
    ));
    assert!(!op.contains(TOKEN) && !reason.contains(TOKEN));
}

#[test]
fn mirror_clone_cap_above_pack_size_succeeds() {
    let src = source_repo(BIG);
    assert!(mirror_clone_with_limits(file_url(&src), TOKEN, limits(300, 8 * 1024 * 1024)).is_ok());
}

#[test]
fn mirror_clone_default_wrapper_still_works() {
    let src = source_repo(1024);
    let (_dir, branch) = mirror_clone(file_url(&src), TOKEN).unwrap();
    assert_eq!(branch, "main");
}

// NOTE: no local-transport tests for `shallow_clone_working_tree*` (libgit2's
// local transport rejects shallow fetch); its enforcement shares the guard
// exercised by the mirror-clone tests above.

// ---------- mirror push (local file:// bare target) ----------

fn bare_target() -> TempDir {
    let dir = TempDir::new().unwrap();
    git2::Repository::init_bare(dir.path()).unwrap();
    dir
}

fn mirror_of(src: &TempDir) -> TempDir {
    mirror_clone_with_limits(file_url(src), TOKEN, generous())
        .unwrap()
        .0
}

#[test]
fn mirror_push_replicates_branches_and_tags_to_bare_target() {
    let src = source_repo(1024);
    let repo = git2::Repository::open(src.path()).unwrap();
    let head = repo.head().unwrap().peel_to_commit().unwrap();
    repo.tag_lightweight("v1", head.as_object(), false).unwrap();
    let mirror = mirror_of(&src);
    let target = bare_target();

    mirror_push_with_limits(&mirror, file_url(&target), TOKEN, generous()).unwrap();

    let pushed = git2::Repository::open(target.path()).unwrap();
    assert_eq!(pushed.refname_to_id("refs/heads/main").unwrap(), head.id());
    assert_eq!(pushed.refname_to_id("refs/tags/v1").unwrap(), head.id());
}

#[test]
fn mirror_push_default_wrapper_works() {
    let src = source_repo(1024);
    let mirror = mirror_of(&src);
    let target = bare_target();
    mirror_push(&mirror, file_url(&target), TOKEN).unwrap();
    assert!(git2::Repository::open(target.path())
        .unwrap()
        .refname_to_id("refs/heads/main")
        .is_ok());
}

#[test]
fn mirror_push_refspecs_are_explicit_and_skip_hidden_pull_refs() {
    let src = source_repo(1024);
    let mirror = mirror_of(&src);
    let repo = git2::Repository::open(mirror.path()).unwrap();
    let id = repo.refname_to_id("refs/heads/main").unwrap();
    repo.reference("refs/pull/1/head", id, true, "test")
        .unwrap();

    let specs = mirror_push_refspecs(&repo).unwrap();

    assert!(specs.contains(&"+refs/heads/main:refs/heads/main".to_string()));
    assert!(specs.iter().all(|s| !s.contains('*')), "{specs:?}");
    assert!(specs.iter().all(|s| !s.contains("refs/pull/")), "{specs:?}");
}

#[test]
fn mirror_push_over_size_cap_aborts_before_upload() {
    let src = source_repo(BIG);
    let mirror = mirror_of(&src);
    let target = bare_target();

    let (op, reason) = expect_git_err(mirror_push_with_limits(
        &mirror,
        file_url(&target),
        TOKEN,
        limits(300, 1024),
    ));

    assert!(op.to_lowercase().contains("mirror push"), "op: {op}");
    assert!(
        reason.to_lowercase().contains("size limit"),
        "reason: {reason}"
    );
    assert!(git2::Repository::open(target.path())
        .unwrap()
        .refname_to_id("refs/heads/main")
        .is_err());
}

#[test]
fn mirror_push_zero_timeout_aborts_with_timeout_error() {
    let src = source_repo(1024);
    let mirror = mirror_of(&src);
    let target = bare_target();

    let (_op, reason) = expect_git_err(mirror_push_with_limits(
        &mirror,
        file_url(&target),
        TOKEN,
        limits(0, u64::MAX),
    ));

    assert!(
        reason.to_lowercase().contains("timeout"),
        "reason: {reason}"
    );
}

#[test]
fn mirror_push_error_does_not_leak_token() {
    let src = source_repo(BIG);
    let mirror = mirror_of(&src);
    let target = bare_target();
    let (op, reason) = expect_git_err(mirror_push_with_limits(
        &mirror,
        file_url(&target),
        TOKEN,
        limits(300, 1024),
    ));
    assert!(!op.contains(TOKEN) && !reason.contains(TOKEN));
}

// ---------------------------------------------------------------------------
// TransferGuard accounting (kills mutants in total_bytes / begin_next_phase /
// on_tick, which the libgit2 integration tests cannot observe directly)
// ---------------------------------------------------------------------------

#[test]
fn guard_total_bytes_starts_at_zero() {
    let guard = TransferGuard::new(limits(300, 1000));
    assert_eq!(guard.total_bytes(), 0);
}

#[test]
fn guard_total_bytes_tracks_current_phase_progress() {
    let guard = TransferGuard::new(limits(300, 1000));
    assert!(guard.on_fetch_progress(100));
    assert_eq!(guard.total_bytes(), 100);
    assert!(guard.on_fetch_progress(250));
    assert_eq!(guard.total_bytes(), 250);
}

#[test]
fn guard_begin_next_phase_folds_bytes_into_base_and_resets_phase() {
    let guard = TransferGuard::new(limits(300, 1000));
    assert!(guard.on_fetch_progress(400));

    guard.begin_next_phase();
    assert_eq!(guard.total_bytes(), 400, "completed phase must be retained");

    // New phase restarts at 0 but is added on top of the base.
    assert!(guard.on_fetch_progress(100));
    assert_eq!(guard.total_bytes(), 500);
}

#[test]
fn guard_begin_next_phase_twice_accumulates_without_double_counting() {
    let guard = TransferGuard::new(limits(300, 10_000));
    assert!(guard.on_fetch_progress(300));
    guard.begin_next_phase();
    // Calling again without new progress must not add the old phase twice.
    guard.begin_next_phase();
    assert_eq!(guard.total_bytes(), 300);
}

#[test]
fn guard_size_cap_applies_across_phases() {
    let guard = TransferGuard::new(limits(300, 1000));
    assert!(guard.on_fetch_progress(600));
    guard.begin_next_phase();

    // 600 + 400 == cap: allowed. 600 + 401: rejected.
    assert!(guard.on_fetch_progress(400));
    assert!(!guard.on_fetch_progress(401));
    assert_eq!(
        guard.violation.get(),
        Some(TransferLimitViolation::SizeExceeded { limit: 1000 })
    );
}

#[test]
fn guard_on_tick_true_when_within_limits() {
    let guard = TransferGuard::new(limits(300, 1000));
    assert!(guard.on_fetch_progress(1000));
    assert!(guard.on_tick());
    assert!(guard.violation.get().is_none());
}

#[test]
fn guard_on_tick_false_when_counted_bytes_exceed_cap() {
    let guard = TransferGuard::new(limits(300, 1000));
    assert!(!guard.on_fetch_progress(1001));
    assert!(!guard.on_tick());
}

#[test]
fn guard_on_tick_false_when_deadline_passed_and_records_timeout() {
    let guard = TransferGuard::new(limits(0, u64::MAX));
    assert!(!guard.on_tick());
    assert!(matches!(
        guard.violation.get(),
        Some(TransferLimitViolation::Timeout { .. })
    ));
}

#[test]
fn guard_git_error_prefers_recorded_violation_over_libgit2_message() {
    let guard = TransferGuard::new(limits(300, 10));
    assert!(!guard.on_fetch_progress(11));
    let err = git2::Error::from_str("callback returned error");
    match guard.git_error("op", &err) {
        SystemError::GitOperation { operation, reason } => {
            assert_eq!(operation, "op");
            assert!(reason.contains("size limit"), "{reason}");
            assert!(!reason.contains("callback returned error"), "{reason}");
        }
        other => panic!("unexpected: {other:?}"),
    }
}
