//! R-015: in a view with a read context, the sequence rows, names and last numbers tell nothing
//! of documents outside it. A context that sees every document keeps them all.

use arco_core::{CorpusInput, DocumentWrite, PersistMode, Vault, VaultOptions};
use arco_proto::{AccessRing, ReadContext, ScopeId};

fn numbered(vault: &Vault, sequence: &str, key: &str, scope: ScopeId) -> String {
    let row = DocumentWrite {
        sequence: Some(sequence.into()),
        ..DocumentWrite::new(CorpusInput {
            key: key.into(),
            title: key.into(),
            original: b"row".to_vec(),
            ring: AccessRing::Public,
            scope,
            segments: vec![],
            claims: vec![],
        })
    };
    let written = vault.transact(0, vec![row]).unwrap();
    written[0].document.key.clone()
}

#[test]
fn a_restricted_view_sees_only_the_rows_names_and_numbers_of_its_documents() {
    let dir = tempfile::tempdir().unwrap();
    let options = VaultOptions {
        main_branch_ring: Some(AccessRing::Secret),
        ..VaultOptions::default()
    };
    let vault = Vault::open_with_options(dir.path(), PersistMode::Buffer, options).unwrap();
    let secret = vault.register_scope("riservato").unwrap();
    // registro: 1 open, 2 hidden. dopo: 1 hidden, 2 open. riservato: only hidden. tolta: removed.
    let open_1 = numbered(&vault, "registro", "registro/{n}", 0);
    let hidden_2 = numbered(&vault, "registro", "registro/{n}", secret);
    let hidden_1 = numbered(&vault, "dopo", "dopo/{n}", secret);
    let open_2 = numbered(&vault, "dopo", "dopo/{n}", 0);
    let only_hidden = numbered(&vault, "riservato/registro", "riservato/{n}", secret);
    let removed = numbered(&vault, "tolta", "tolta/{n}", 0);
    vault.purge_document(&removed).unwrap();

    let full = ReadContext {
        max_ring: AccessRing::Secret,
        allowed_scopes: vec![secret],
    };
    let owner = vault.snapshot_for(0, None, &full).unwrap();
    assert_eq!(
        owner.sequence_names().unwrap(),
        ["dopo", "registro", "riservato/registro", "tolta"]
    );
    assert_eq!(
        owner.sequence_numbers("registro").unwrap(),
        (2, vec![(1, open_1.clone()), (2, hidden_2)])
    );

    let context = ReadContext {
        max_ring: AccessRing::Secret,
        allowed_scopes: vec![],
    };
    let reader = vault.snapshot_for(0, None, &context).unwrap();
    assert_eq!(
        reader.sequence_names().unwrap(),
        ["dopo", "registro", "tolta"]
    );
    // The hidden row has the highest number: the last number does not tell it.
    assert_eq!(
        reader.sequence_numbers("registro").unwrap(),
        (1, vec![(1, open_1)])
    );
    // A hidden row below a visible one: the true last number tells nothing more.
    assert_eq!(
        reader.sequence_numbers("dopo").unwrap(),
        (2, vec![(2, open_2)])
    );
    assert_eq!(
        reader.sequence_numbers("riservato/registro").unwrap(),
        (0, vec![])
    );
    // A removed row is not hidden: its number is not given again.
    assert_eq!(reader.sequence_numbers("tolta").unwrap().0, 1);
    let _ = (hidden_1, only_hidden);
    // Vault::snapshot has a context too: public ring, global scope.
    assert_eq!(
        vault.snapshot().unwrap().sequence_names().unwrap(),
        reader.sequence_names().unwrap()
    );
}
