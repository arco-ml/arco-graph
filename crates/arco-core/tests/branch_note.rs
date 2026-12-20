//! R-015: an import marks a branch it finished writing with a note. The branch stays active,
//! its revision does not move, and a closed branch or main cannot take a note.

use arco_core::{PersistMode, Vault};
use arco_proto::{BranchState, ReadContext};

#[test]
fn a_note_goes_on_an_active_child_branch_only_and_keeps_it_active() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let record = |id| {
        vault
            .branches_for(&ReadContext::default())
            .unwrap()
            .into_iter()
            .find(|record| record.branch_id == id)
            .unwrap()
    };
    let branch = vault.fork(0, "arcopack", "import").unwrap().branch_id;
    let before = record(branch);
    vault.note_branch(branch, "completo: 1 documenti").unwrap();
    let after = record(branch);
    assert_eq!(after.outcome_note, "completo: 1 documenti");
    assert_eq!(after.state, BranchState::Active);
    assert_eq!(after.head_rev, before.head_rev);

    for (id, note) in [(0, "x"), (branch, " ")] {
        let error = vault.note_branch(id, note).unwrap_err().to_string();
        assert!(
            error.contains("a branch note needs a child branch and text"),
            "{error}"
        );
    }
    vault.discard(branch, "scartato").unwrap();
    let error = vault.note_branch(branch, "tardi").unwrap_err().to_string();
    assert!(error.contains("branch is closed"), "{error}");
    assert_eq!(record(branch).outcome_note, "scartato");
}
