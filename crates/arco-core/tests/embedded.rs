use arco_core::{Error, PersistMode, Vault};
use arco_proto::{Endpoint, GraphBatch, NewEdge, NewNode};

fn original(kind: &str, bytes: &[u8]) -> NewNode {
    NewNode::public(kind, bytes)
}

#[test]
fn committed_graph_and_original_are_consistent_after_reopen() {
    let directory = tempfile::tempdir().unwrap();
    let from;
    let to;
    let bytes = b"\xef\xbb\xbf# Titolo\r\n\r\nOriginale  \n";
    {
        let vault = Vault::open(directory.path(), PersistMode::SyncAll).unwrap();
        let old_snapshot = vault.snapshot().unwrap();
        let commit = vault
            .graph_put_batch(GraphBatch {
                nodes: vec![original("note", bytes), original("note", b"Secondo")],
                edges: vec![NewEdge {
                    properties: Default::default(),
                    source: Endpoint::New(0),
                    predicate: "mentions".into(),
                    target: Endpoint::New(1),
                }],
            })
            .unwrap();
        (from, to) = (commit.nodes[0], commit.nodes[1]);
        assert_eq!(commit.revision, 1);
        assert_eq!(old_snapshot.revision(), 0);
        assert!(old_snapshot.node(from).unwrap().is_none());
        assert!(old_snapshot.outgoing(from, "mentions").unwrap().is_empty());
    }

    let vault = Vault::open(directory.path(), PersistMode::SyncAll).unwrap();
    let snapshot = vault.snapshot().unwrap();
    assert_eq!(snapshot.revision(), 1);
    assert!(snapshot.node(to).unwrap().is_some());
    assert_eq!(
        snapshot
            .outgoing(from, "mentions")
            .unwrap()
            .into_iter()
            .collect::<Vec<_>>(),
        [to]
    );
    assert_eq!(
        snapshot
            .incoming(to, "mentions")
            .unwrap()
            .into_iter()
            .collect::<Vec<_>>(),
        [from]
    );
    assert_eq!(
        snapshot.original(from).unwrap().as_deref(),
        Some(bytes.as_slice())
    );
}

#[test]
fn rejected_batch_changes_neither_graph_nor_allocators() {
    let directory = tempfile::tempdir().unwrap();
    let vault = Vault::open(directory.path(), PersistMode::SyncAll).unwrap();
    let original_commit = vault
        .graph_put_batch(GraphBatch {
            nodes: vec![original("note", b"primo")],
            edges: vec![],
        })
        .unwrap();
    let present = original_commit.nodes[0];
    let rejected = vault.graph_put_batch(GraphBatch {
        nodes: vec![original("note", b"rifiutato")],
        edges: vec![
            NewEdge {
                properties: Default::default(),
                source: Endpoint::Existing(present),
                predicate: "mentions".into(),
                target: Endpoint::New(0),
            },
            NewEdge {
                properties: Default::default(),
                source: Endpoint::New(0),
                predicate: "other".into(),
                target: Endpoint::New(1),
            },
        ],
    });

    assert!(matches!(rejected, Err(Error::Invalid(_))));
    let snapshot = vault.snapshot().unwrap();
    assert_eq!(snapshot.revision(), original_commit.revision);
    assert!(snapshot.node(present + 1).unwrap().is_none());
    assert!(snapshot.outgoing(present, "mentions").unwrap().is_empty());
    drop(snapshot);

    let accepted = vault
        .graph_put_batch(GraphBatch {
            nodes: vec![original("note", b"secondo")],
            edges: vec![NewEdge {
                properties: Default::default(),
                source: Endpoint::Existing(present),
                predicate: "mentions".into(),
                target: Endpoint::New(0),
            }],
        })
        .unwrap();
    assert_eq!(accepted.revision, original_commit.revision + 1);
    assert_eq!(accepted.nodes, [present + 1]);
    drop(vault);

    let reopened = Vault::open(directory.path(), PersistMode::SyncAll).unwrap();
    let snapshot = reopened.snapshot().unwrap();
    assert_eq!(snapshot.revision(), accepted.revision);
    assert_eq!(
        snapshot.incoming(present + 1, "mentions").unwrap().min(),
        Some(present)
    );
    assert_eq!(
        snapshot.original(present + 1).unwrap().as_deref(),
        Some(b"secondo".as_slice())
    );
}

#[test]
fn fork_replays_its_fixed_base_and_keeps_inherited_removals_after_checkpoint() {
    let directory = tempfile::tempdir().unwrap();
    let get = |uid| Endpoint::Existing(uid);
    let (source, inherited, root_later, branch, before_remove, checkpoint);
    {
        let vault = Vault::open(directory.path(), PersistMode::SyncAll).unwrap();
        let base = vault
            .graph_put_batch(GraphBatch {
                nodes: vec![original("note", b"source"), original("note", b"base")],
                edges: vec![NewEdge {
                    properties: Default::default(),
                    source: Endpoint::New(0),
                    predicate: "mentions".into(),
                    target: Endpoint::New(1),
                }],
            })
            .unwrap();
        (source, inherited) = (base.nodes[0], base.nodes[1]);
        let child = vault.fork(0, "idea", "explore alternatives").unwrap();
        branch = child.branch_id;
        before_remove = child.head_rev;
        root_later = vault
            .graph_put_batch(GraphBatch {
                nodes: vec![original("note", b"root later")],
                edges: vec![NewEdge {
                    properties: Default::default(),
                    source: get(source),
                    predicate: "mentions".into(),
                    target: Endpoint::New(0),
                }],
            })
            .unwrap()
            .nodes[0];
        vault
            .remove_edge_on(branch, source, "mentions", inherited)
            .unwrap();
        let mut last = 0;
        for _ in 0..7 {
            last = vault
                .graph_put_batch_on(
                    branch,
                    GraphBatch {
                        nodes: vec![original("note", b"child")],
                        edges: vec![NewEdge {
                            properties: Default::default(),
                            source: get(source),
                            predicate: "mentions".into(),
                            target: Endpoint::New(0),
                        }],
                    },
                )
                .unwrap()
                .revision;
        }
        checkpoint = last;
    }

    let vault = Vault::open(directory.path(), PersistMode::SyncAll).unwrap();
    let main = vault.snapshot().unwrap();
    assert_eq!(main.outgoing(source, "mentions").unwrap().len(), 2);
    assert!(
        main.outgoing(source, "mentions")
            .unwrap()
            .contains(root_later)
    );
    let historical = vault.snapshot_on(branch, Some(before_remove)).unwrap();
    assert_eq!(
        historical
            .outgoing(source, "mentions")
            .unwrap()
            .into_iter()
            .collect::<Vec<_>>(),
        [inherited]
    );
    let after_checkpoint = vault.snapshot_on(branch, Some(checkpoint)).unwrap();
    let listed = after_checkpoint.outgoing(source, "mentions").unwrap();
    assert_eq!(listed.len(), 7);
    assert!(!listed.contains(inherited));
    assert!(!listed.contains(root_later));
    assert!(
        after_checkpoint
            .incoming(inherited, "mentions")
            .unwrap()
            .is_empty()
    );
    assert!(after_checkpoint.node(root_later).unwrap().is_none());
}

#[test]
fn concurrent_writers_and_readers_share_hot_postings_without_partial_commits() {
    let directory = tempfile::tempdir().unwrap();
    let vault = Vault::open(directory.path(), PersistMode::SyncAll).unwrap();
    let source = vault
        .graph_put_batch(GraphBatch {
            nodes: vec![original("note", b"source")],
            edges: vec![],
        })
        .unwrap()
        .nodes[0];

    let add = || {
        let uid = vault
            .graph_put_batch(GraphBatch {
                nodes: vec![original("note", b"target")],
                edges: vec![NewEdge {
                    properties: Default::default(),
                    source: Endpoint::New(0),
                    predicate: "mentions".into(),
                    target: Endpoint::Existing(source),
                }],
            })
            .unwrap()
            .nodes[0];
        vault.index_motif(0, &[uid, source], &["mentions"]).unwrap()
    };
    let hash = add();
    let start = std::sync::Barrier::new(24);
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                start.wait();
                for _ in 0..6 {
                    assert_eq!(add(), hash);
                }
            });
        }
        for _ in 0..16 {
            scope.spawn(|| {
                start.wait();
                for _ in 0..32 {
                    let snapshot = vault.snapshot().unwrap();
                    let arcs = snapshot.incoming(source, "mentions").unwrap();
                    let motifs = snapshot.motif_roots(hash).unwrap();
                    assert!(motifs.is_subset(&arcs));
                    assert_eq!(arcs.len() + motifs.len(), snapshot.revision() - 1);
                    assert_eq!(snapshot.visible_mask().unwrap().len(), arcs.len() + 1);
                    for uid in arcs {
                        assert!(snapshot.node(uid).unwrap().is_some());
                        assert!(snapshot.outgoing(uid, "mentions").unwrap().contains(source));
                    }
                }
            });
        }
    });
    drop(vault);
    let vault = Vault::open(directory.path(), PersistMode::SyncAll).unwrap();
    let snapshot = vault.snapshot().unwrap();
    assert_eq!(snapshot.revision(), 99);
    assert_eq!(snapshot.incoming(source, "mentions").unwrap().len(), 49);
    assert_eq!(snapshot.motif_roots(hash).unwrap().len(), 49);
}

#[test]
fn scoped_motif_validates_all_witnesses_and_respects_historical_removal() {
    use arco_proto::{AccessRing, BranchPolicy, Pattern, ReadContext};
    let directory = tempfile::tempdir().unwrap();
    let vault = Vault::open(directory.path(), PersistMode::SyncAll).unwrap();
    let root = vault
        .graph_put_batch(GraphBatch {
            nodes: vec![original("note", b"public")],
            edges: vec![],
        })
        .unwrap()
        .nodes[0];
    let restricted = vault
        .fork_with_policy(
            0,
            "restricted",
            "classified premise",
            Some(BranchPolicy {
                ring: AccessRing::Operational,
                scopes: vec![2, 1, 2],
            }),
        )
        .unwrap();
    let too_narrow = ReadContext {
        max_ring: AccessRing::Operational,
        allowed_scopes: vec![1],
    };
    let allowed = ReadContext {
        max_ring: AccessRing::Operational,
        allowed_scopes: vec![1, 2],
    };
    let mut private = original("note", b"detail");
    private.scope_id = 2;
    private.access_ring = AccessRing::Operational;

    let result = vault.graph_put_batch(GraphBatch {
        nodes: vec![original("note", b"ok"), private],
        edges: vec![],
    });
    assert!(matches!(result, Err(Error::AclBranchViolation)));
    let mut private = original("note", b"detail");
    private.scope_id = 2;
    private.access_ring = AccessRing::Operational;
    let target = vault
        .graph_put_batch_on(
            restricted.branch_id,
            GraphBatch {
                nodes: vec![private],
                edges: vec![NewEdge {
                    properties: Default::default(),
                    source: Endpoint::Existing(root),
                    predicate: "mentions".into(),
                    target: Endpoint::New(0),
                }],
            },
        )
        .unwrap()
        .nodes[0];
    let hash = vault
        .index_motif(restricted.branch_id, &[root, target], &["mentions"])
        .unwrap();
    let before_remove = vault
        .snapshot_for(restricted.branch_id, None, &allowed)
        .unwrap();
    assert_eq!(before_remove.motif_roots(hash).unwrap().min(), Some(root));
    assert!(before_remove.visible_mask().unwrap().contains(target));
    assert!(
        vault
            .snapshot_for(restricted.branch_id, None, &too_narrow)
            .is_err()
    );
    assert!(
        vault
            .snapshot()
            .unwrap()
            .motif_roots(hash)
            .unwrap()
            .is_empty()
    );
    assert!(
        vault
            .snapshot()
            .unwrap()
            .original(target)
            .unwrap()
            .is_none()
    );

    let predicate = Pattern::Predicate("mentions".into());
    assert!(
        before_remove
            .pattern_intersect(&predicate)
            .unwrap()
            .contains(root)
    );

    vault
        .remove_edge_on(restricted.branch_id, root, "mentions", target)
        .unwrap();
    assert!(
        vault
            .snapshot_for(restricted.branch_id, None, &allowed)
            .unwrap()
            .motif_roots(hash)
            .unwrap()
            .is_empty()
    );
    assert!(
        vault
            .snapshot_for(restricted.branch_id, None, &allowed)
            .unwrap()
            .pattern_intersect(&predicate)
            .unwrap()
            .is_empty()
    );
    assert_eq!(before_remove.motif_roots(hash).unwrap().min(), Some(root));
    assert_eq!(
        vault
            .snapshot_for(
                restricted.branch_id,
                Some(before_remove.revision()),
                &allowed
            )
            .unwrap()
            .motif_roots(hash)
            .unwrap()
            .min(),
        Some(root)
    );
}

#[test]
fn three_way_merge_publishes_nodes_edges_and_motifs_in_one_revision() {
    use arco_proto::Pattern;
    let directory = tempfile::tempdir().unwrap();
    let vault = Vault::open(directory.path(), PersistMode::SyncAll).unwrap();
    let source = vault
        .graph_put_batch(GraphBatch {
            nodes: vec![original("note", b"source")],
            edges: vec![],
        })
        .unwrap()
        .nodes[0];
    let child = vault
        .fork(0, "new material", "append an example")
        .unwrap()
        .branch_id;
    let in_parent = vault
        .graph_put_batch(GraphBatch {
            nodes: vec![original("note", b"independent parent node")],
            edges: vec![],
        })
        .unwrap()
        .nodes[0];
    let target = vault
        .graph_put_batch_on(
            child,
            GraphBatch {
                nodes: vec![original("note", b"child node")],
                edges: vec![NewEdge {
                    properties: Default::default(),
                    source: Endpoint::Existing(source),
                    predicate: "mentions".into(),
                    target: Endpoint::New(0),
                }],
            },
        )
        .unwrap()
        .nodes[0];
    let hash = vault
        .index_motif(child, &[source, target], &["mentions"])
        .unwrap();
    let before = vault.snapshot().unwrap();
    let merged = vault.merge(child).unwrap();
    assert!(before.node(target).unwrap().is_none());
    assert!(before.motif_roots(hash).unwrap().is_empty());
    let after = vault.snapshot().unwrap();
    assert_eq!(after.revision(), merged);
    assert!(after.node(in_parent).unwrap().is_some());
    assert_eq!(
        after.original(target).unwrap().as_deref(),
        Some(b"child node".as_slice())
    );
    assert!(after.outgoing(source, "mentions").unwrap().contains(target));
    assert!(after.incoming(target, "mentions").unwrap().contains(source));
    assert!(after.visible_mask().unwrap().contains(target));
    assert_eq!(
        after
            .pattern_intersect(&Pattern::Motif(hash))
            .unwrap()
            .min(),
        Some(source)
    );
    assert!(vault.merge(child).is_err());
}

#[test]
fn merge_rejects_a_new_parent_edge_incident_to_a_deleted_node() {
    let directory = tempfile::tempdir().unwrap();
    let vault = Vault::open(directory.path(), PersistMode::SyncAll).unwrap();
    let ids = vault
        .graph_put_batch(GraphBatch {
            nodes: vec![original("note", b"from"), original("note", b"to")],
            edges: vec![],
        })
        .unwrap()
        .nodes;
    let child = vault
        .fork(0, "delete", "remove the old target")
        .unwrap()
        .branch_id;
    vault.delete_node_on(child, ids[1]).unwrap();
    let child_view = vault.snapshot_on(child, None).unwrap();
    assert!(!child_view.visible_mask().unwrap().contains(ids[1]));
    let parent_commit = vault
        .graph_put_batch(GraphBatch {
            nodes: vec![],
            edges: vec![NewEdge {
                properties: Default::default(),
                source: Endpoint::Existing(ids[0]),
                predicate: "mentions".into(),
                target: Endpoint::Existing(ids[1]),
            }],
        })
        .unwrap();
    assert!(matches!(vault.merge(child), Err(Error::MergeConflict(_))));
    let view = vault.snapshot().unwrap();
    assert_eq!(view.revision(), parent_commit.revision);
    assert!(view.outgoing(ids[0], "mentions").unwrap().contains(ids[1]));
    assert!(view.original(ids[1]).unwrap().is_some());
}

#[test]
fn merge_checks_destination_acl_even_when_parent_has_not_changed_the_node() {
    use arco_proto::{AccessRing, BranchPolicy};
    for advance_parent in [false, true] {
        let directory = tempfile::tempdir().unwrap();
        let vault = Vault::open(directory.path(), PersistMode::SyncAll).unwrap();
        let child = vault
            .fork_with_policy(
                0,
                "private",
                "scope two",
                Some(BranchPolicy {
                    ring: AccessRing::Operational,
                    scopes: vec![2],
                }),
            )
            .unwrap()
            .branch_id;
        let mut private = original("note", b"private");
        private.scope_id = 2;
        let uid = vault
            .graph_put_batch_on(
                child,
                GraphBatch {
                    nodes: vec![private],
                    edges: vec![],
                },
            )
            .unwrap()
            .nodes[0];
        if advance_parent {
            vault
                .graph_put_batch(GraphBatch {
                    nodes: vec![original("note", b"independent")],
                    edges: vec![],
                })
                .unwrap();
        }
        let before = vault.snapshot().unwrap().revision();
        assert!(matches!(vault.merge(child), Err(Error::AclBranchViolation)));
        assert_eq!(vault.snapshot().unwrap().revision(), before);
        assert!(vault.snapshot().unwrap().node(uid).unwrap().is_none());
    }
}

#[test]
fn restricted_branch_does_not_change_observable_query_results() {
    use arco_proto::{AccessRing, BranchPolicy, BranchState, Direction, Pattern, ReadContext};
    let directory = tempfile::tempdir().unwrap();
    let vault = Vault::open(directory.path(), PersistMode::SyncAll).unwrap();
    let anchor = vault
        .graph_put_batch(GraphBatch {
            nodes: vec![original("note", b"known context")],
            edges: vec![],
        })
        .unwrap()
        .nodes[0];
    let allowed_context = ReadContext {
        max_ring: AccessRing::Operational,
        allowed_scopes: vec![1],
    };
    let full_context = ReadContext {
        max_ring: AccessRing::Operational,
        allowed_scopes: vec![1, 2],
    };
    let public = vault
        .fork_for_node(0, "known", "public attempt", anchor, None)
        .unwrap();
    vault.discard(public.branch_id, "no improvement").unwrap();
    let before = vault.snapshot_for(0, None, &allowed_context).unwrap();
    let prior_guard = before.orthogonal_guard(anchor).unwrap();
    assert_eq!(prior_guard.len(), 1);
    assert_eq!(prior_guard[0].state, BranchState::Discarded);
    let branch = vault
        .fork_for_node(
            0,
            "other",
            "restricted attempt",
            anchor,
            Some(BranchPolicy {
                ring: AccessRing::Operational,
                scopes: vec![1, 2],
            }),
        )
        .unwrap();
    let mut private = original("note", b"fine detail");
    private.scope_id = 2;
    let hidden = vault
        .graph_put_batch_on(
            branch.branch_id,
            GraphBatch {
                nodes: vec![private],
                edges: vec![NewEdge {
                    properties: Default::default(),
                    source: Endpoint::Existing(anchor),
                    predicate: "mentions".into(),
                    target: Endpoint::New(0),
                }],
            },
        )
        .unwrap()
        .nodes[0];
    let motif = vault
        .index_motif(branch.branch_id, &[anchor, hidden], &["mentions"])
        .unwrap();
    vault
        .discard(branch.branch_id, "restricted outcome")
        .unwrap();
    let after = vault.snapshot_for(0, None, &allowed_context).unwrap();
    assert_eq!(
        after
            .traverse(anchor, "mentions", 4, Direction::Both)
            .unwrap(),
        before
            .traverse(anchor, "mentions", 4, Direction::Both)
            .unwrap()
    );
    assert_eq!(
        after.pattern_intersect(&Pattern::Motif(motif)).unwrap(),
        before.pattern_intersect(&Pattern::Motif(motif)).unwrap()
    );
    assert_eq!(after.orthogonal_guard(anchor).unwrap(), prior_guard);
    assert!(after.original(hidden).unwrap().is_none());
    let privileged = vault.snapshot_for(0, None, &full_context).unwrap();
    assert!(
        privileged
            .orthogonal_guard(anchor)
            .unwrap()
            .iter()
            .any(|hint| hint.outcome == "restricted outcome")
    );
}

#[test]
fn three_predicate_intersection_keeps_fork_and_revision_semantics() {
    use arco_proto::{AccessRing, BranchPolicy, Pattern, ReadContext};

    let directory = tempfile::tempdir().unwrap();
    let all = Pattern::All(
        ["a", "b", "c"]
            .map(|label| Pattern::Predicate(label.into()))
            .to_vec(),
    );
    let (source, fork_rev, child, nested);
    {
        let vault = Vault::open(directory.path(), PersistMode::SyncAll).unwrap();
        let commit = vault
            .graph_put_batch(GraphBatch {
                nodes: vec![
                    original("note", b"source"),
                    original("note", b"old"),
                    original("note", b"alternative"),
                ],
                edges: ["a", "b", "c"]
                    .map(|label| NewEdge {
                        properties: Default::default(),
                        source: Endpoint::New(0),
                        predicate: label.into(),
                        target: Endpoint::New(1),
                    })
                    .into_iter()
                    .collect(),
            })
            .unwrap();
        source = commit.nodes[0];
        let old = commit.nodes[1];
        let alternative = commit.nodes[2];
        // A second outgoing c edge keeps the source indexed when the first one is removed.
        vault
            .graph_put_batch(GraphBatch {
                nodes: vec![],
                edges: vec![NewEdge {
                    properties: Default::default(),
                    source: Endpoint::Existing(source),
                    predicate: "c".into(),
                    target: Endpoint::Existing(alternative),
                }],
            })
            .unwrap();
        let fork = vault.fork(0, "child", "original three predicates").unwrap();
        fork_rev = fork.head_rev;
        child = fork.branch_id;
        nested = vault
            .fork(child, "nested", "keep the anchored view")
            .unwrap()
            .branch_id;

        vault.remove_edge_on(child, source, "c", old).unwrap();
        assert!(
            vault
                .snapshot_on(child, None)
                .unwrap()
                .pattern_intersect(&all)
                .unwrap()
                .contains(source)
        );
        vault
            .remove_edge_on(child, source, "c", alternative)
            .unwrap();
        assert!(
            vault
                .snapshot_on(child, None)
                .unwrap()
                .pattern_intersect(&all)
                .unwrap()
                .is_empty()
        );

        let restricted = vault
            .fork_with_policy(
                child,
                "private",
                "scope-limited target",
                Some(BranchPolicy {
                    ring: AccessRing::Operational,
                    scopes: vec![1, 2],
                }),
            )
            .unwrap()
            .branch_id;
        let mut hidden = original("note", b"restricted target");
        hidden.scope_id = 2;
        vault
            .graph_put_batch_on(
                restricted,
                GraphBatch {
                    nodes: vec![hidden],
                    edges: vec![NewEdge {
                        properties: Default::default(),
                        source: Endpoint::Existing(source),
                        predicate: "c".into(),
                        target: Endpoint::New(0),
                    }],
                },
            )
            .unwrap();
        assert!(
            vault
                .snapshot_for(
                    restricted,
                    None,
                    &ReadContext {
                        max_ring: AccessRing::Operational,
                        allowed_scopes: vec![1],
                    }
                )
                .is_err()
        );
        let authorized = vault
            .snapshot_for(
                restricted,
                None,
                &ReadContext {
                    max_ring: AccessRing::Operational,
                    allowed_scopes: vec![1, 2],
                },
            )
            .unwrap();
        assert_eq!(
            authorized
                .pattern_intersect(&all)
                .unwrap()
                .into_iter()
                .collect::<Vec<_>>(),
            [source]
        );
        assert!(vault.merge(restricted).is_err());

        assert!(
            vault
                .snapshot()
                .unwrap()
                .pattern_intersect(&all)
                .unwrap()
                .contains(source)
        );
        vault.merge(child).unwrap();
        let current = vault.snapshot().unwrap();
        assert!(current.pattern_intersect(&all).unwrap().is_empty());
        assert!(
            current
                .pattern_intersect(&Pattern::Not(Box::new(all.clone())))
                .unwrap()
                .contains(source)
        );
    }
    let vault = Vault::open(directory.path(), PersistMode::SyncAll).unwrap();
    assert!(
        vault
            .snapshot()
            .unwrap()
            .pattern_intersect(&all)
            .unwrap()
            .is_empty()
    );
    for view in [
        vault.snapshot_on(child, Some(fork_rev)).unwrap(),
        vault.snapshot_on(nested, None).unwrap(),
    ] {
        assert_eq!(
            view.pattern_intersect(&all)
                .unwrap()
                .into_iter()
                .collect::<Vec<_>>(),
            [source]
        );
    }

    drop(vault);
    {
        let database = fjall::Database::builder(directory.path()).open().unwrap();
        let metadata = database
            .keyspace("ks_meta", fjall::KeyspaceCreateOptions::default)
            .unwrap();
        metadata.remove("predicate_index_v1_head").unwrap();
        database.persist(PersistMode::SyncAll).unwrap();
    }
    let legacy = Vault::open(directory.path(), PersistMode::SyncAll).unwrap();
    assert!(
        legacy
            .snapshot()
            .unwrap()
            .pattern_intersect(&all)
            .unwrap()
            .is_empty()
    );
    for view in [
        legacy.snapshot_on(child, Some(fork_rev)).unwrap(),
        legacy.snapshot_on(nested, None).unwrap(),
    ] {
        assert_eq!(
            view.pattern_intersect(&all)
                .unwrap()
                .into_iter()
                .collect::<Vec<_>>(),
            [source]
        );
    }
}

#[test]
fn contiguous_postings_keep_normalized_predicates_and_history_after_reopen() {
    let directory = tempfile::tempdir().unwrap();
    let (branch, revision_at_fork, revision_at_checkpoint, source, targets, inherited);
    {
        let vault = Vault::open(directory.path(), PersistMode::SyncAll).unwrap();
        let commit = vault
            .graph_put_batch(GraphBatch {
                nodes: (0..67).map(|_| original("note", b"node")).collect(),
                edges: (2..67)
                    .map(|target| NewEdge {
                        properties: Default::default(),
                        source: Endpoint::New(1),
                        predicate: if target % 2 == 0 {
                            "café"
                        } else {
                            "cafe\u{301}"
                        }
                        .into(),
                        target: Endpoint::New(target),
                    })
                    .collect(),
            })
            .unwrap();
        source = commit.nodes[0];
        inherited = commit.nodes[1];
        targets = commit.nodes[2..].to_vec();
        let fork = vault.fork(0, "dense", "contiguous UID history").unwrap();
        branch = fork.branch_id;
        revision_at_fork = fork.head_rev;
        vault
            .remove_edge_on(0, inherited, "café", targets[1])
            .unwrap();
        vault
            .remove_edge_on(branch, inherited, "cafe\u{301}", targets[0])
            .unwrap();

        let mut last = 0;
        for _ in 0..16 {
            last = vault
                .graph_put_batch_on(
                    branch,
                    GraphBatch {
                        nodes: vec![],
                        edges: targets
                            .iter()
                            .enumerate()
                            .map(|(index, &target)| NewEdge {
                                properties: Default::default(),
                                source: Endpoint::Existing(source),
                                predicate: if index % 2 == 0 {
                                    "café"
                                } else {
                                    "cafe\u{301}"
                                }
                                .into(),
                                target: Endpoint::Existing(target),
                            })
                            .collect(),
                    },
                )
                .unwrap()
                .revision;
        }
        revision_at_checkpoint = last;
    }

    let vault = Vault::open(directory.path(), PersistMode::SyncAll).unwrap();
    let base = vault.snapshot_on(branch, Some(revision_at_fork)).unwrap();
    let checkpoint = vault
        .snapshot_on(branch, Some(revision_at_checkpoint))
        .unwrap();
    assert_eq!(
        base.incoming(targets[0], "café")
            .unwrap()
            .into_iter()
            .collect::<Vec<_>>(),
        [inherited]
    );
    assert_eq!(
        checkpoint
            .incoming(targets[0], "café")
            .unwrap()
            .into_iter()
            .collect::<Vec<_>>(),
        [source]
    );
    assert_eq!(
        checkpoint
            .incoming(targets[1], "cafe\u{301}")
            .unwrap()
            .into_iter()
            .collect::<Vec<_>>(),
        [source, inherited]
    );
    assert_eq!(
        checkpoint
            .traverse(source, "café", 1, arco_proto::Direction::Forward)
            .unwrap()
            .into_iter()
            .collect::<Vec<_>>(),
        targets
    );
    assert_eq!(
        checkpoint
            .traverse(source, "café", 4, arco_proto::Direction::Forward)
            .unwrap()
            .into_iter()
            .collect::<Vec<_>>(),
        targets
    );
    let reverse_reach = checkpoint
        .traverse(source, "café", 2, arco_proto::Direction::Both)
        .unwrap();
    assert!(reverse_reach.contains(inherited));
    assert_eq!(reverse_reach.len(), targets.len() as u64 + 1);
    assert!(base.outgoing(source, "café").unwrap().is_empty());
}

#[test]
fn bitmap_checkpoints_preserve_scope_and_last_edge_removals() {
    use arco_proto::{AccessRing, BranchPolicy, Direction, Pattern, ReadContext};

    let directory = tempfile::tempdir().unwrap();
    let context = ReadContext {
        max_ring: AccessRing::Operational,
        allowed_scopes: vec![2],
    };
    let all = Pattern::All(
        ["a", "b", "c"]
            .map(|label| Pattern::Predicate(label.into()))
            .to_vec(),
    );
    let (branch, nested, source, target, before_delete);
    {
        let vault = Vault::open(directory.path(), PersistMode::Buffer).unwrap();
        branch = vault
            .fork_with_policy(
                0,
                "scoped",
                "checkpoint fixture",
                Some(BranchPolicy {
                    ring: context.max_ring,
                    scopes: context.allowed_scopes.clone(),
                }),
            )
            .unwrap()
            .branch_id;
        let private_node = || {
            let mut node = original("note", b"scoped");
            node.access_ring = AccessRing::Operational;
            node.scope_id = 2;
            node
        };
        let commit = vault
            .graph_put_batch_on(
                branch,
                GraphBatch {
                    nodes: vec![original("note", b"root"), private_node()],
                    edges: ["a", "b", "c"]
                        .map(|label| NewEdge {
                            properties: Default::default(),
                            source: Endpoint::New(0),
                            predicate: label.into(),
                            target: Endpoint::New(1),
                        })
                        .into_iter()
                        .collect(),
                },
            )
            .unwrap();
        (source, target, before_delete) = (commit.nodes[0], commit.nodes[1], commit.revision);
        nested = vault
            .fork(branch, "nested", "retain original scope")
            .unwrap()
            .branch_id;
        vault.delete_node_on(branch, target).unwrap();
        for _ in 0..65 {
            vault
                .graph_put_batch_on(
                    branch,
                    GraphBatch {
                        nodes: vec![private_node(), private_node()],
                        edges: vec![NewEdge {
                            properties: Default::default(),
                            source: Endpoint::New(0),
                            predicate: "c".into(),
                            target: Endpoint::New(1),
                        }],
                    },
                )
                .unwrap();
        }
        vault.flush().unwrap();
    }

    let vault = Vault::open(directory.path(), PersistMode::Buffer).unwrap();
    let active = vault.snapshot_for(branch, None, &context).unwrap();
    assert!(!active.visible_mask().unwrap().contains(target));
    assert!(
        active
            .traverse(source, "c", 1, Direction::Forward)
            .unwrap()
            .is_empty()
    );
    assert!(active.pattern_intersect(&all).unwrap().is_empty());
    for historical in [
        vault
            .snapshot_for(branch, Some(before_delete), &context)
            .unwrap(),
        vault.snapshot_for(nested, None, &context).unwrap(),
    ] {
        assert!(historical.visible_mask().unwrap().contains(target));
        assert!(
            historical
                .traverse(source, "c", 1, Direction::Forward)
                .unwrap()
                .contains(target)
        );
        assert_eq!(
            historical.pattern_intersect(&all).unwrap().min(),
            Some(source)
        );
    }
    assert!(vault.snapshot_on(branch, None).is_err());
}

#[test]
fn node_promotion_is_versioned_and_merged_without_copying_the_blob() {
    use arco_proto::{EpistemicStatus, ReadContext};
    let dir = tempfile::tempdir().unwrap();
    let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
    let context = ReadContext::default();
    let root = vault
        .graph_put_batch(GraphBatch {
            nodes: vec![original("proposal", b"same original")],
            edges: vec![],
        })
        .unwrap();
    let uid = root.nodes[0];
    let before = vault.snapshot().unwrap().node(uid).unwrap().unwrap();
    let child = vault
        .fork(0, "review", "verify the data")
        .unwrap()
        .branch_id;
    vault
        .update_node_cognition(
            child,
            uid,
            Some(EpistemicStatus::Approved),
            Some(17),
            &context,
        )
        .unwrap();
    assert_eq!(
        vault.snapshot().unwrap().node(uid).unwrap().unwrap(),
        before
    );
    vault.merge(child).unwrap();
    let after = vault.snapshot().unwrap().node(uid).unwrap().unwrap();
    assert_eq!(
        (after.raw_blob_id, after.status, after.horizon),
        (before.raw_blob_id, EpistemicStatus::Approved, 17)
    );
    let fork = vault
        .fork(0, "other", "divergent classifications")
        .unwrap()
        .branch_id;
    vault
        .update_node_cognition(fork, uid, Some(EpistemicStatus::DeadEnd), None, &context)
        .unwrap();
    let parent_rev = vault
        .update_node_cognition(0, uid, Some(EpistemicStatus::RolledBack), None, &context)
        .unwrap();
    assert!(matches!(
        vault.merge(fork),
        Err(arco_core::Error::MergeConflict(_))
    ));
    assert_eq!(vault.snapshot().unwrap().revision(), parent_rev);
    assert_eq!(
        vault
            .snapshot_on(0, Some(root.revision))
            .unwrap()
            .node(uid)
            .unwrap()
            .unwrap(),
        before
    );
}
