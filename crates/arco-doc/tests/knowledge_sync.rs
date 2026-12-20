//! Public SDK with real storage and concurrent writers; no production test hooks.
use arco_core::{PersistMode, Vault};
use arco_doc::{export_knowledge_text, sync_knowledge};
use arco_proto::{BranchState, GraphBatch, NewNode, ReadContext};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

fn nodes(v: &Vault, names: impl Iterator<Item = String>) {
    let nodes = names
        .map(|key| NewNode {
            key: Some(key),
            kind: "nota".into(),
            original: b"content".to_vec(),
            ..NewNode::public("nota", b"content")
        })
        .collect();
    v.graph_put_batch(GraphBatch {
        nodes,
        edges: vec![],
    })
    .unwrap();
}

fn wait_for_fork(v: &Vault, ctx: &ReadContext) -> u64 {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(b) = v
            .branches_for(ctx)
            .unwrap()
            .into_iter()
            .find(|b| b.name == "arco-conoscenza" && b.state == BranchState::Active)
        {
            return b.branch_id;
        }
        assert!(
            Instant::now() < deadline,
            "import fork never became visible"
        );
        std::thread::yield_now();
    }
}

fn export(v: &Vault, ctx: &ReadContext, repo: &Path) {
    export_knowledge_text(v, ctx, repo, true).unwrap();
}

#[test]
fn operational_cas_failure_reports_shared_commit_and_equal_retry_only_confirms_base() {
    let root = tempfile::tempdir().unwrap();
    let source = Vault::open(root.path().join("source"), PersistMode::Buffer).unwrap();
    let shared = Vault::open(root.path().join("shared"), PersistMode::Buffer).unwrap();
    let op = Vault::open(root.path().join("op"), PersistMode::Buffer).unwrap();
    let ctx = ReadContext::default();
    let repo = root.path().join("repo");
    source.set_project("p", false, "test").unwrap();
    nodes(&source, (0..600).map(|i| format!("p:nota/{i:04}")));
    export(&source, &ctx, &repo);
    let concurrent = BTreeMap::from([("p:nota/concurrent".into(), [42; 32])]);
    let report = std::thread::scope(|scope| {
        let run = scope.spawn(|| sync_knowledge(&shared, &ctx, &repo, true, &op, "test").unwrap());
        wait_for_fork(&shared, &ctx);
        op.confirm_knowledge_alignment("p", &BTreeMap::new(), &concurrent)
            .unwrap();
        run.join().unwrap()
    });
    assert!(report.applicato, "{report:?}");
    assert!(!report.base_confermata);
    assert!(!report.esito_incerto);
    assert!(report.ramo_attesa.is_none());
    assert!(
        report
            .errore
            .as_ref()
            .unwrap()
            .contains("changed since comparison")
    );
    assert_eq!(report.risultato.nodi, 600);
    assert_eq!(op.knowledge_alignment("p").unwrap(), concurrent);
    assert!(
        shared
            .snapshot()
            .unwrap()
            .node_by_key("p:nota/0599")
            .unwrap()
            .is_some()
    );
    let revision = shared.snapshot().unwrap().revision();
    let retry = sync_knowledge(&shared, &ctx, &repo, true, &op, "test").unwrap();
    assert!(!retry.applicato, "{retry:?}");
    assert!(retry.base_confermata, "{retry:?}");
    assert!(retry.errore.is_none());
    assert_eq!(shared.snapshot().unwrap().revision(), revision);
    let base = op.knowledge_alignment("p").unwrap();
    assert_eq!(base.len(), 601);
    assert_eq!(base["p:nota/concurrent"], [42; 32]);
    assert!(shared.verify_storage().unwrap().ok);
    assert!(op.verify_storage().unwrap().ok);
}

#[test]
fn concurrent_main_edit_refuses_merge_retains_waiting_branch_and_does_not_confirm_base() {
    let root = tempfile::tempdir().unwrap();
    let source = Vault::open(root.path().join("source"), PersistMode::Buffer).unwrap();
    let shared = Vault::open(root.path().join("shared"), PersistMode::Buffer).unwrap();
    let op = Vault::open(root.path().join("op"), PersistMode::Buffer).unwrap();
    let ctx = ReadContext::default();
    let repo = root.path().join("repo");
    source.set_project("p", false, "test").unwrap();
    nodes(&source, std::iter::once("p:nota/a".into()));
    export(&source, &ctx, &repo);
    assert!(
        sync_knowledge(&shared, &ctx, &repo, true, &op, "test")
            .unwrap()
            .base_confermata
    );
    let base = op.knowledge_alignment("p").unwrap();
    let uid = shared
        .snapshot()
        .unwrap()
        .node_by_key("p:nota/a")
        .unwrap()
        .unwrap();
    let input = source.snapshot().unwrap();
    let original = input.node_by_key("p:nota/a").unwrap().unwrap();
    let expected = input.node(original).unwrap().unwrap();
    source
        .revise_keyed_node(
            0,
            NewNode {
                key: Some("p:nota/a".into()),
                kind: "nota".into(),
                original: b"file edit".to_vec(),
                ..NewNode::public("nota", b"file edit")
            },
            &expected,
            &ctx,
        )
        .unwrap();
    nodes(&source, (0..600).map(|i| format!("p:nota/new{i:04}")));
    export(&source, &ctx, &repo);
    let (branch, report) = std::thread::scope(|scope| {
        let run = scope.spawn(|| sync_knowledge(&shared, &ctx, &repo, true, &op, "test").unwrap());
        let branch = wait_for_fork(&shared, &ctx);
        shared
            .update_node_cognition(0, uid, None, Some(7), &ctx)
            .unwrap();
        (branch, run.join().unwrap())
    });
    assert!(!report.applicato, "{report:?}");
    assert!(!report.base_confermata);
    assert!(report.esito_incerto); // Public merge errors do not promise absence of persisted writes.
    assert_eq!(report.ramo_attesa, Some(branch));
    assert!(report.errore.unwrap().contains("merge not confirmed"));
    assert_eq!(op.knowledge_alignment("p").unwrap(), base);
    let main = shared.snapshot().unwrap();
    assert_eq!(main.node(uid).unwrap().unwrap().horizon, 7);
    assert_eq!(main.original(uid).unwrap().unwrap(), b"content");
    assert!(main.node_by_key("p:nota/new0000").unwrap().is_none());
    let staged = shared.snapshot_on(branch, None).unwrap();
    assert_eq!(staged.original(uid).unwrap().unwrap(), b"file edit");
    assert!(staged.node_by_key("p:nota/new0599").unwrap().is_some());
    // A stopped import is visible to the next read-only comparison and is not discarded for him.
    let preview = arco_doc::compare_knowledge(&shared, &ctx, &repo, true, Some(&op)).unwrap();
    assert!(
        preview
            .problemi
            .iter()
            .any(|p| p.chiave.is_none() && p.motivo.contains("stopped halfway"))
    );
    assert!(shared.verify_storage().unwrap().ok);
    assert!(op.verify_storage().unwrap().ok);
}

#[test]
fn operational_cas_retry_recovers_unresolved_intents_without_rewriting_shared_content() {
    let root = tempfile::tempdir().unwrap();
    let source = Vault::open(root.path().join("source"), PersistMode::Buffer).unwrap();
    let shared = Vault::open(root.path().join("shared"), PersistMode::Buffer).unwrap();
    let op = Vault::open(root.path().join("op"), PersistMode::Buffer).unwrap();
    let ctx = ReadContext::default();
    let repo = root.path().join("repo");
    source.set_project("p", false, "test").unwrap();
    nodes(&source, (0..600).map(|i| format!("p:nota/{i:04}")));
    let a = source
        .snapshot()
        .unwrap()
        .node_by_key("p:nota/0000")
        .unwrap()
        .unwrap();
    let mut target = NewNode::public("nota", b"foreign");
    target.key = Some("other:nota/x".into());
    source
        .graph_put_batch(GraphBatch {
            nodes: vec![target],
            edges: vec![arco_proto::NewEdge {
                source: arco_proto::Endpoint::Existing(a),
                target: arco_proto::Endpoint::New(0),
                predicate: "pending".into(),
                properties: Default::default(),
            }],
        })
        .unwrap();
    export(&source, &ctx, &repo);
    let concurrent = BTreeMap::from([("p:nota/concurrent".into(), [42; 32])]);
    let report = std::thread::scope(|scope| {
        let run = scope.spawn(|| sync_knowledge(&shared, &ctx, &repo, true, &op, "test").unwrap());
        wait_for_fork(&shared, &ctx);
        op.confirm_knowledge_alignment("p", &BTreeMap::new(), &concurrent)
            .unwrap();
        run.join().unwrap()
    });
    assert!(report.applicato);
    assert!(!report.base_confermata);
    assert!(report.riferimenti_conservati.is_none());
    assert!(op.knowledge_state("p").unwrap().references.is_empty());
    let revision = shared.snapshot().unwrap().revision();
    let retry = sync_knowledge(&shared, &ctx, &repo, true, &op, "test").unwrap();
    assert!(!retry.applicato, "{retry:?}");
    assert!(retry.base_confermata, "{retry:?}");
    assert_eq!(retry.riferimenti_conservati, Some(1));
    assert_eq!(shared.snapshot().unwrap().revision(), revision);
    let state = op.knowledge_state("p").unwrap();
    assert_eq!(state.references.len(), 1);
    assert_eq!(state.alignment.len(), 601);
    assert_eq!(state.references[0].target, "other:nota/x");
}
