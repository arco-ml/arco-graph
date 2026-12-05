use arco_core::{CorpusInput, PersistMode, Vault};
use arco_doc::{
    Format, ScopeMapping, SearchIndex, SyncBinding, SyncOutcome, export_pack, extract, import_pack,
    sync_markdown,
};
use arco_proto::{AccessRing, BranchPolicy, EdgeProperties, EpistemicStatus, ReadContext};

fn input(key: &str, bytes: &[u8]) -> CorpusInput {
    let (segments, claims) = extract(Format::Markdown, key, bytes).unwrap();
    CorpusInput {
        key: key.into(),
        title: key.into(),
        original: bytes.to_vec(),
        ring: AccessRing::Public,
        scope: 0,
        segments,
        claims,
    }
}

const A: &[u8] = b"| Subject | Predicate | Object |\n|---|---|---|\n| component: ESP32 DevKit | uses | component: OLED |\n";
const B: &[u8] = b"| Subject | Predicate | Object |\n|---|---|---|\n| COMPONENT: esp32  devkit | uses | component: OLED |\n";

#[test]
fn portable_snapshot_excludes_all_model_cache_records() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    vault.import_document(0, input("one", A)).unwrap();
    let ctx = ReadContext::default();
    let export = || export_pack(&vault, 0, None, &ctx, "portable").unwrap();
    let before = export();
    let model = [17; 32];
    let text = *blake3::hash(A).as_bytes();
    vault
        .passage_embedding_cache()
        .unwrap()
        .put(&model, &[(text, 1.0_f32.to_le_bytes().to_vec())])
        .unwrap();
    let after = export();
    assert_eq!(before, after);
    let target_dir = tempfile::tempdir().unwrap();
    let target = Vault::open(target_dir.path(), PersistMode::Buffer).unwrap();
    import_pack(&target, 0, &ctx, &after, &ScopeMapping::default()).unwrap();
    assert_eq!(
        target
            .passage_embedding_cache()
            .unwrap()
            .get(&model, &[text])
            .unwrap(),
        [None]
    );
}

#[test]
fn document_versions_share_entities_and_retire_individual_claims() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let (one, _) = vault.import_document(0, input("one", A)).unwrap();
    let (two, _) = vault.import_document(0, input("two", B)).unwrap();
    assert_eq!(one.claims[0].subject_uid, two.claims[0].subject_uid);
    assert_eq!(one.claims[0].object_uid, two.claims[0].object_uid);
    assert_ne!(one.uid, two.uid);
    let child = vault
        .fork(0, "child", "test inherited corpus")
        .unwrap()
        .branch_id;
    let (replacement, written) = vault
        .import_document(0, input("one", b"Relazione ritirata."))
        .unwrap();
    assert!(written);
    let (retry, written) = vault
        .import_document(0, input("one", b"Relazione ritirata."))
        .unwrap();
    assert!(!written);
    assert_eq!(retry.uid, replacement.uid);
    let live = vault.snapshot().unwrap();
    let older = vault.snapshot_on(0, Some(two.revision)).unwrap();
    let inherited = vault.snapshot_on(child, None).unwrap();
    for old in [older, inherited] {
        let docs = old.corpus_documents().unwrap();
        assert_eq!(docs.iter().flat_map(|doc| &doc.claims).count(), 2);
        assert_eq!(old.original(docs[0].uid).unwrap().unwrap(), A);
    }
    let docs = live.corpus_documents().unwrap();
    assert!(docs[0].claims.is_empty());
    assert_eq!(docs[1].claims.len(), 1);
    assert!(
        SearchIndex::build(&live)
            .unwrap()
            .search("esp32", 99)
            .iter()
            .all(|hit| hit.key == "two")
    );
}

#[test]
fn corpus_merge_keeps_source_view_and_rejects_scope_loss() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let child = vault
        .fork(0, "same policy", "promote document")
        .unwrap()
        .branch_id;
    let (source, _) = vault.import_document(child, input("one", A)).unwrap();
    vault.merge(child).unwrap();
    let stored = vault.snapshot().unwrap().corpus_documents().unwrap();
    assert_eq!(stored[0].branch, child);
    assert_eq!(stored[0].revision, source.revision);

    let restricted = vault
        .fork_with_policy(
            0,
            "secret",
            "private document",
            Some(BranchPolicy {
                ring: AccessRing::Secret,
                scopes: vec![2],
            }),
        )
        .unwrap()
        .branch_id;
    // Even a public document can disclose information via a restricted branch.
    vault
        .import_document(restricted, input("hidden", A))
        .unwrap();
    let index = SearchIndex::build(&vault.snapshot().unwrap()).unwrap();
    let public_before = index.search("esp32", 50);
    let similar_before = index.similar("esp32", 50);
    assert!(matches!(
        vault.merge(restricted),
        Err(arco_core::Error::AclBranchViolation)
    ));
    let index = SearchIndex::build(&vault.snapshot().unwrap()).unwrap();
    let public_after = index.search("esp32", 50);
    assert_eq!(similar_before, index.similar("esp32", 50));
    assert_eq!(public_before, public_after);
}

#[test]
fn arcopack_preserves_originals_and_quarantines_unknown_scope() {
    let source_dir = tempfile::tempdir().unwrap();
    let destination_dir = tempfile::tempdir().unwrap();
    let source = Vault::open(source_dir.path(), PersistMode::Buffer).unwrap();
    let target = Vault::open(destination_dir.path(), PersistMode::Buffer).unwrap();
    let scope = source.register_scope("documents").unwrap();
    let branch = source
        .fork_with_policy(
            0,
            "data",
            "scope test",
            Some(BranchPolicy {
                ring: AccessRing::Operational,
                scopes: vec![scope],
            }),
        )
        .unwrap()
        .branch_id;
    let context = ReadContext {
        max_ring: AccessRing::Operational,
        allowed_scopes: vec![scope],
    };
    let mut data = input("one", A);
    data.scope = scope;
    data.ring = AccessRing::Operational;
    source.import_document(branch, data).unwrap();
    target.register_scope("different").unwrap();
    let bytes = export_pack(&source, branch, None, &context, "fixture-source").unwrap();

    let operator = ReadContext {
        max_ring: AccessRing::Operational,
        allowed_scopes: vec![],
    };
    let result = import_pack(&target, 0, &operator, &bytes, &ScopeMapping::default()).unwrap();
    assert_eq!(result.documents, 1);
    assert_eq!(result.quarantine.len(), 1);
    assert!(target.snapshot_for(result.branch, None, &operator).is_err());
    let quarantine = target.register_scope(&result.quarantine[0]).unwrap();
    assert_ne!(quarantine, scope);
    let reader = ReadContext {
        max_ring: AccessRing::Operational,
        allowed_scopes: vec![quarantine],
    };
    let view = target.snapshot_for(result.branch, None, &reader).unwrap();
    let docs = view.corpus_documents().unwrap();
    assert_eq!(docs[0].scope, quarantine);
    assert_eq!(docs[0].claims.len(), 1);
    assert_eq!(view.original(docs[0].uid).unwrap().unwrap(), A);
}

#[test]
fn sync_preserves_bom_crlf_and_refuses_conflicting_edits() {
    let dir = tempfile::tempdir().unwrap();
    let vault_dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(vault_dir.path(), PersistMode::Buffer).unwrap();
    let path = dir.path().join("note.md");
    let state = dir.path().join("state.json");
    let context = ReadContext::default();
    let initial = b"\xef\xbb\xbf# Fonte\r\n";
    std::fs::write(&path, initial).unwrap();
    let sync = || {
        sync_markdown(
            &vault,
            &context,
            SyncBinding {
                branch: 0,
                key: "note",
                path: &path,
                state_path: &state,
                ring: AccessRing::Public,
                scope: 0,
            },
        )
        .unwrap()
    };
    assert_eq!(sync(), SyncOutcome::Imported);
    let first = vault.snapshot().unwrap().corpus_documents().unwrap();
    assert_eq!(
        vault
            .snapshot()
            .unwrap()
            .original(first[0].uid)
            .unwrap()
            .unwrap(),
        initial
    );
    assert_eq!(sync(), SyncOutcome::Current);

    let remote = b"\xef\xbb\xbf# Cambio dal vault\r\n";
    vault.import_document(0, input("note", remote)).unwrap();
    assert_eq!(sync(), SyncOutcome::Exported);
    assert_eq!(std::fs::read(&path).unwrap(), remote);
    assert_eq!(sync(), SyncOutcome::Current);
    std::fs::write(&path, b"local").unwrap();
    vault.import_document(0, input("note", b"remote")).unwrap();
    assert_eq!(sync(), SyncOutcome::Conflict);
    assert_eq!(std::fs::read(&path).unwrap(), b"local");
}

// Captured from the default native-edge exporter at commit 862583e.
const CITED_V2: &[u8] = include_bytes!("fixtures/cited-native-v2.arcopack");

fn check_cited_use(
    vault: &Vault,
    branch: arco_proto::BranchId,
    reader: &ReadContext,
    [document, source, target]: [arco_proto::Uid; 3],
    expected: &EdgeProperties,
) -> arco_proto::EdgeCitation {
    let view = vault.snapshot_for(branch, None, reader).unwrap();
    assert!(view.outgoing(source, "uses").unwrap().contains(target));
    assert_eq!(
        view.edge_properties(source, "uses", target)
            .unwrap()
            .as_ref(),
        Some(expected)
    );
    let citation = view.edge_citation(source, "uses", target).unwrap().unwrap();
    assert_eq!(citation.document, document);
    assert_eq!(citation.lines, arco_proto::LineRange { first: 1, last: 1 });
    let cited = vault
        .snapshot_for(citation.branch, Some(citation.revision), reader)
        .unwrap();
    assert_eq!(cited.original(document).unwrap().unwrap(), b"Evidence\r\n");
    assert_eq!(view.original(source).unwrap().unwrap(), b"One");
    assert_eq!(view.original(target).unwrap().unwrap(), b"Two");
    citation
}

#[test]
fn arcopack_restores_native_edges_and_their_citations_at_remapped_uids() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let reader = ReadContext::default();
    let mapping = ScopeMapping::default();
    let first = import_pack(&vault, 0, &reader, CITED_V2, &mapping).unwrap();
    assert_eq!((first.nodes, first.edges), (3, 2));
    check_cited_use(
        &vault,
        first.branch,
        &reader,
        [1, 2, 3],
        &EdgeProperties::default(),
    );
    let bytes = export_pack(&vault, first.branch, None, &reader, "native-fixture").unwrap();
    assert_eq!(bytes, CITED_V2);
    let next = import_pack(&vault, 0, &reader, &bytes, &mapping).unwrap();
    check_cited_use(
        &vault,
        next.branch,
        &reader,
        [4, 5, 6],
        &EdgeProperties::default(),
    );
    let view = vault.snapshot_on(next.branch, None).unwrap();
    assert!(view.outgoing(6, "reverse").unwrap().contains(5));
}

#[test]
fn r08_approved_edge_and_its_source_survive_pack_restore() {
    use arco_proto::{Endpoint, GraphBatch, NewEdge, NewNode};

    let source_dir = tempfile::tempdir().unwrap();
    let dest_dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(source_dir.path(), PersistMode::Buffer).unwrap();
    let reader = ReadContext::default();
    let staff = ReadContext {
        max_ring: AccessRing::Secret,
        allowed_scopes: vec![],
    };
    let mapping = ScopeMapping::default();
    let base = import_pack(&vault, 0, &reader, CITED_V2, &mapping)
        .unwrap()
        .branch;
    let review = vault
        .fork_with_policy(
            base,
            "review",
            "private decision",
            Some(BranchPolicy {
                ring: AccessRing::Secret,
                scopes: vec![],
            }),
        )
        .unwrap()
        .branch_id;
    let extracted = EdgeProperties::default();
    let approved = EdgeProperties {
        status: EpistemicStatus::Approved,
        confidence: 92,
        weight_cost: 2.5,
        ..Default::default()
    };
    let citation = check_cited_use(&vault, review, &staff, [1, 2, 3], &extracted);
    let write = |properties| GraphBatch {
        nodes: vec![],
        edges: vec![NewEdge {
            source: Endpoint::Existing(2),
            predicate: "uses".into(),
            target: Endpoint::Existing(3),
            properties,
        }],
    };
    vault
        .graph_put_batch_on(review, write(approved.clone()))
        .unwrap();
    assert_eq!(
        check_cited_use(&vault, review, &staff, [1, 2, 3], &approved),
        citation
    );
    vault
        .graph_put_batch_on(review, write(extracted.clone()))
        .unwrap();
    vault.flush().unwrap();
    drop(vault);

    let reopened = Vault::open(source_dir.path(), PersistMode::Buffer).unwrap();
    assert_eq!(
        check_cited_use(&reopened, review, &staff, [1, 2, 3], &approved),
        citation
    );
    assert!(export_pack(&reopened, review, None, &reader, "native-fixture").is_err());
    let public_bytes = export_pack(&reopened, base, None, &reader, "native-fixture").unwrap();
    assert_eq!(public_bytes, CITED_V2);
    let pack = export_pack(&reopened, review, None, &staff, "native-fixture").unwrap();

    let destination = Vault::open(dest_dir.path(), PersistMode::Buffer).unwrap();
    destination
        .graph_put_batch(GraphBatch {
            nodes: vec![NewNode::public("note", b"Already exists")],
            edges: vec![],
        })
        .unwrap();
    assert!(import_pack(&destination, 0, &reader, &pack, &mapping).is_err());
    let restored = import_pack(&destination, 0, &staff, &pack, &mapping).unwrap();
    assert_eq!((restored.nodes, restored.edges), (3, 2));
    destination.flush().unwrap();
    drop(destination);

    let destination = Vault::open(dest_dir.path(), PersistMode::Buffer).unwrap();
    assert!(
        destination
            .snapshot_for(restored.branch, None, &reader)
            .is_err()
    );
    let remapped = check_cited_use(&destination, restored.branch, &staff, [2, 3, 4], &approved);
    assert_eq!(remapped.branch, restored.branch);
    let view = destination
        .snapshot_for(restored.branch, None, &staff)
        .unwrap();
    assert_eq!(view.original(1).unwrap().unwrap(), b"Already exists");
    assert!(view.outgoing(4, "reverse").unwrap().contains(3));
    assert_eq!(
        view.edge_properties(4, "reverse", 3).unwrap(),
        Some(extracted)
    );
}

#[test]
fn reimported_markdown_keeps_its_approved_native_edge_and_cited_line() {
    use arco_proto::{Endpoint, LineRange, NewEdge, SourcedBatch, SourcedEdge};
    let original = tempfile::tempdir().unwrap();
    let destination = tempfile::tempdir().unwrap();
    let vault = Vault::open(original.path(), PersistMode::Buffer).unwrap();
    let (document, _) = vault.import_document(0, input("guide", A)).unwrap();
    let claim = &document.claims[0];
    let approved = EdgeProperties {
        status: EpistemicStatus::Approved,
        confidence: 92,
        ..Default::default()
    };
    let lines = LineRange { first: 3, last: 3 };
    let (decision, _) = vault
        .graph_put_sourced_batch_on(
            0,
            SourcedBatch {
                document: document.uid,
                nodes: vec![],
                edges: vec![SourcedEdge {
                    edge: NewEdge {
                        source: Endpoint::Existing(claim.subject_uid),
                        predicate: claim.predicate.clone(),
                        target: Endpoint::Existing(claim.object_uid),
                        properties: approved.clone(),
                    },
                    lines,
                }],
            },
        )
        .unwrap();
    let (retry, written) = vault.import_document(0, input("guide", A)).unwrap();
    assert!(!written);
    assert_eq!(retry.uid, document.uid);
    assert_eq!(vault.snapshot().unwrap().revision(), decision.revision);

    let reader = ReadContext::default();
    let pack = export_pack(&vault, 0, None, &reader, "guides").unwrap();
    let restored = Vault::open(destination.path(), PersistMode::Buffer).unwrap();
    let branch = import_pack(&restored, 0, &reader, &pack, &ScopeMapping::default())
        .unwrap()
        .branch;
    let view = restored.snapshot_for(branch, None, &reader).unwrap();
    let docs = view.corpus_documents().unwrap();
    let [doc] = docs.as_slice() else {
        panic!("expected one restored source")
    };
    let [claim] = doc.claims.as_slice() else {
        panic!("expected one documented relation")
    };
    assert_eq!(
        view.edge_properties(claim.subject_uid, &claim.predicate, claim.object_uid)
            .unwrap(),
        Some(approved)
    );
    let citation = view
        .edge_citation(claim.subject_uid, &claim.predicate, claim.object_uid)
        .unwrap()
        .unwrap();
    assert_eq!((citation.document, citation.lines), (doc.uid, lines));
    assert_eq!(
        restored
            .snapshot_for(citation.branch, Some(citation.revision), &reader)
            .unwrap()
            .original(citation.document)
            .unwrap()
            .unwrap(),
        A
    );
}

#[test]
fn persisted_search_preserves_acl_forks_and_citations_after_restart() {
    fn equivalent(view: &arco_core::GraphSnapshot<'_>) -> SearchIndex {
        let rebuilt = SearchIndex::build(view).unwrap();
        let stored = SearchIndex::load(view).unwrap();
        for term in [
            "ESP32",
            "Esp",
            "I²C",
            "é",
            "e\u{301}",
            "I",
            "",
            "absent",
            "board only",
        ] {
            for limit in [0, 1, 20] {
                assert_eq!(rebuilt.search(term, limit), stored.search(term, limit));
            }
        }
        for term in ["ESP32", "display I²C", ""] {
            assert_eq!(rebuilt.similar(term, 20), stored.similar(term, 20));
        }
        stored
    }

    let temp = tempfile::tempdir().unwrap();
    let public = ReadContext::default();
    let vault = Vault::open(temp.path(), PersistMode::Buffer).unwrap();
    let scope = vault.register_scope("hardware").unwrap();
    let (first, _) = vault
        .import_document(
            0,
            input(
                "board only",
                "ESP32 with écran I²C\n\nESP32 with serial".as_bytes(),
            ),
        )
        .unwrap();
    let (other, _) = vault.import_document(0, input("zzz", A)).unwrap();
    let before_private = equivalent(&vault.snapshot().unwrap());
    let public_hits = before_private.search("ESP32", 20);
    let public_rank = before_private.similar("ESP32 écran", 20);
    assert_eq!(public_hits.first().unwrap().document, first.uid);
    assert_eq!(public_hits.last().unwrap().document, other.uid);
    assert_eq!(public_hits.first().unwrap().title, "board only");
    assert!(matches!(
        public_hits.first().unwrap().location,
        arco_core::SourceLocation::Lines { first: 1, .. }
    ));
    let secret_context = ReadContext {
        max_ring: AccessRing::Secret,
        allowed_scopes: vec![scope],
    };
    let hidden = vault
        .fork_with_policy(
            0,
            "restricted",
            "alternate documentation",
            Some(BranchPolicy {
                ring: AccessRing::Secret,
                scopes: vec![scope],
            }),
        )
        .unwrap()
        .branch_id;
    let mut private = input("000-private", b"ESP32 ESP32");
    private.ring = AccessRing::Secret;
    private.scope = scope;
    let (private, _) = vault.import_document(hidden, private).unwrap();
    let public_after = equivalent(&vault.snapshot().unwrap());
    assert_eq!(public_after.search("ESP32", 20), public_hits);
    assert_eq!(public_after.similar("ESP32 écran", 20), public_rank);
    assert!(vault.snapshot_for(hidden, None, &public).is_err());
    assert!(
        vault
            .snapshot_for(
                hidden,
                None,
                &ReadContext {
                    max_ring: AccessRing::Secret,
                    allowed_scopes: Vec::new(),
                }
            )
            .is_err()
    );

    let child = vault
        .fork(0, "pinned fork", "keep old source")
        .unwrap()
        .branch_id;
    let merge_child = vault
        .fork(0, "to merge", "publish new source")
        .unwrap()
        .branch_id;
    let (merged, _) = vault
        .import_document(merge_child, input("zzz", b"ESP32 via UART"))
        .unwrap();
    vault.merge(merge_child).unwrap();
    let (replacement, _) = vault
        .import_document(0, input("board only", b"ESP32 with SPI"))
        .unwrap();
    vault.delete_node_on(0, replacement.uid).unwrap();
    vault.flush().unwrap();
    drop(vault);

    let vault = Vault::open(temp.path(), PersistMode::Buffer).unwrap();
    assert_eq!(vault.backfill_search_index().unwrap(), 0);
    let live = equivalent(&vault.snapshot().unwrap());
    let remaining = live.search("ESP32", 20);
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].document, merged.uid);
    assert_eq!(remaining[0].branch, merge_child);
    assert_eq!(remaining[0].revision, merged.revision);
    assert!(live.search("with SPI", 20).is_empty());
    let historical = equivalent(&vault.snapshot_on(0, Some(replacement.revision)).unwrap());
    assert_eq!(
        historical.search("with SPI", 20)[0].document,
        replacement.uid
    );
    let inherited = equivalent(&vault.snapshot_on(child, None).unwrap());
    assert_eq!(inherited.search("ESP32", 20), public_hits);
    let hidden_view = vault.snapshot_for(hidden, None, &secret_context).unwrap();
    let hidden_index = equivalent(&hidden_view);
    assert_eq!(hidden_index.search("ESP32", 20)[0].document, private.uid);
    let current_public = equivalent(&vault.snapshot().unwrap());
    assert_eq!(current_public.search("ESP32", 20), remaining);
}

#[test]
#[cfg(feature = "compatibility-profile")]
fn prose_relations_keep_the_original_line_in_text_and_markdown() {
    let source = b"# Login\n\nThe Grid in the LoginView binds to the RegisterCommand in the LoginViewModel class.";
    for format in [Format::Text, Format::Markdown] {
        let (segments, claims) = extract(format, "Login", source).unwrap();
        let [binding, owner] = claims.as_slice() else {
            panic!("expected the binding and command owner");
        };
        assert_eq!(binding.predicate, "collega_comando");
        assert_eq!(owner.predicate, "definisce_comando");
        assert_eq!(binding.object, owner.object);
        assert_eq!(binding.object.name, "LoginViewModel.RegisterCommand");
        for claim in claims {
            assert_eq!(
                segments[claim.segment as usize].location,
                arco_core::SourceLocation::Lines { first: 3, last: 3 }
            );
        }
    }
}

#[test]
#[cfg(feature = "compatibility-profile")]
fn new_document_relations_respect_forks_revisions_and_scope_after_reopen() {
    let directory = tempfile::tempdir().unwrap();
    let vault = Vault::open(directory.path(), PersistMode::Buffer).unwrap();
    let scope = vault.register_scope("restricted sources").unwrap();
    let (first, _) = vault
        .import_document(0, input("Manual", b"The app sends requests over HTTP."))
        .unwrap();
    let fork = vault
        .fork(0, "frozen", "original protocol")
        .unwrap()
        .branch_id;
    let private_branch = vault
        .fork_with_policy(
            0,
            "restricted",
            "classified source",
            Some(BranchPolicy {
                ring: AccessRing::Secret,
                scopes: vec![scope],
            }),
        )
        .unwrap()
        .branch_id;
    let mut confidential = input("Restricted manual", b"The board sends data over UART.");
    confidential.ring = AccessRing::Secret;
    confidential.scope = scope;
    vault.import_document(private_branch, confidential).unwrap();

    let replacement = b"The app sends requests over HTTPS.";
    let (latest, _) = vault
        .import_document(0, input("Manual", replacement))
        .unwrap();
    let (retry, written) = vault
        .import_document(0, input("Manual", replacement))
        .unwrap();
    assert!(!written);
    assert_eq!(latest.uid, retry.uid);
    assert_eq!(latest.revision, retry.revision);
    vault.flush().unwrap();
    drop(vault);

    let vault = Vault::open(directory.path(), PersistMode::Buffer).unwrap();
    let historical = vault.snapshot_on(0, Some(first.revision)).unwrap();
    let inherited = vault.snapshot_on(fork, None).unwrap();
    let root = vault.snapshot().unwrap();
    for (view, original, protocol) in [
        (historical, &first, "HTTP"),
        (inherited, &first, "HTTP"),
        (root, &latest, "HTTPS"),
    ] {
        let graph = arco_doc::CorpusGraph::build(&view).unwrap();
        let [edge] = graph.relations() else {
            panic!("expected one authorized protocol");
        };
        assert_eq!(edge.object.name, protocol);
        assert_eq!(edge.sources[0].document, original.uid);
        assert_eq!(edge.sources[0].revision, original.revision);
        assert_eq!(
            edge.sources[0].location,
            arco_core::SourceLocation::Lines { first: 1, last: 1 }
        );
    }
    assert!(vault.snapshot_on(private_branch, None).is_err());
    let denied_scope = ReadContext {
        max_ring: AccessRing::Secret,
        allowed_scopes: vec![],
    };
    assert!(
        vault
            .snapshot_for(private_branch, None, &denied_scope)
            .is_err()
    );
    let authorized = ReadContext {
        max_ring: AccessRing::Secret,
        allowed_scopes: vec![scope],
    };
    let view = vault
        .snapshot_for(private_branch, None, &authorized)
        .unwrap();
    let graph = arco_doc::CorpusGraph::build(&view).unwrap();
    assert_eq!(
        graph
            .relations()
            .iter()
            .map(|edge| edge.object.name.as_str())
            .collect::<Vec<_>>(),
        ["HTTP", "UART"],
    );
}

#[test]
fn snapshot_v2_rejects_reclassifying_confirmed_endpoints() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let (public, _) = vault.import_document(0, input("one", A)).unwrap();
    let physical = &public.claims[0];
    let refs = [arco_core::EntityRef {
        entity: physical.subject.clone(),
        uid: physical.subject_uid,
    }];
    let branch = vault
        .fork_with_policy(
            0,
            "staff",
            "inspection",
            Some(BranchPolicy {
                ring: AccessRing::Secret,
                scopes: vec![],
            }),
        )
        .unwrap()
        .branch_id;
    let staff = ReadContext {
        max_ring: AccessRing::Secret,
        allowed_scopes: vec![],
    };
    let mut secret = input("two", A);
    secret.ring = AccessRing::Secret;
    vault
        .import_document_with_refs(branch, secret, &refs)
        .unwrap();
    assert!(
        export_pack(&vault, branch, None, &staff, "test")
            .unwrap_err()
            .to_string()
            .contains("cannot restore cross-ACL")
    );
    let bytes = export_pack(&vault, 0, None, &staff, "test").unwrap();
    let mut wrong_acl: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let nodes = wrong_acl["nodes"].as_array_mut().unwrap();
    nodes
        .iter_mut()
        .find(|node| node["uid"] == public.uid)
        .unwrap()["ring"] = serde_json::json!("Secret");
    let before = vault.branches_for(&staff).unwrap().len();
    assert!(
        import_pack(
            &vault,
            0,
            &staff,
            &serde_json::to_vec(&wrong_acl).unwrap(),
            &ScopeMapping::default()
        )
        .unwrap_err()
        .to_string()
        .contains("cannot restore cross-ACL")
    );
    assert_eq!(vault.branches_for(&staff).unwrap().len(), before);
}
