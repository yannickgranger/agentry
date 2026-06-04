//! Tests for the formatter role's `FormatOutcome` vocabulary (#1581).

use agentry_role_runtime::formatter::FormatOutcome;
use agentry_role_runtime::git_diff::CommitAndPushOutcome;

#[test]
fn format_outcome_maps_commit_outcome() {
    assert_eq!(
        FormatOutcome::from_commit(&CommitAndPushOutcome::Pushed),
        FormatOutcome::Reformatted
    );
    assert_eq!(
        FormatOutcome::from_commit(&CommitAndPushOutcome::NothingToCommit),
        FormatOutcome::AlreadyClean
    );
}

#[test]
fn format_outcome_labels_are_stable() {
    assert_eq!(FormatOutcome::Reformatted.label(), "reformatted");
    assert_eq!(FormatOutcome::AlreadyClean.label(), "already_clean");
}
