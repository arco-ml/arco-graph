//! K2: the shared zone of a project (`<progetto>.condivisa`) keeps only Public and Operational.
//! A document, a node or a branch above Operational is refused with its own error and nothing is
//! written; a main branch or a branch above Operational keeps the vault from opening as a shared
//! zone. A vault that is not a shared zone behaves as before.

use arco_core::{CorpusInput, DocumentWrite, Error, PersistMode, Result, Vault, VaultOptions};
use arco_proto::{AccessRing, BranchPolicy, GraphBatch, NewNode, ReadContext};

fn options(shared_zone: bool, main: AccessRing) -> VaultOptions {
    VaultOptions {
        shared_zone,
        main_branch_ring: Some(main),
        ..VaultOptions::default()
    }
}

fn note(key: &str, ring: AccessRing) -> DocumentWrite {
    DocumentWrite::new(CorpusInput {
        key: key.into(),
        title: key.into(),
        original: key.as_bytes().into(),
        ring,
        scope: 0,
        segments: vec![],
        claims: vec![],
    })
}

fn node(ring: AccessRing) -> GraphBatch {
    let mut node = NewNode::public("decisione", b"solo rust".to_vec());
    node.access_ring = ring;
    GraphBatch {
        nodes: vec![node],
        edges: vec![],
    }
}

fn refused<T>(result: Result<T>, ring: AccessRing) {
    match result.err() {
        Some(Error::SharedZoneRing { ring: got }) => assert_eq!(got, ring),
        other => panic!("expected the shared zone refusal for {ring:?}, got {other:?}"),
    }
}

#[test]
fn a_shared_zone_takes_public_and_operational_and_refuses_the_rest() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let vault = Vault::open_with_options(
        dir.path(),
        PersistMode::Buffer,
        options(true, AccessRing::Operational),
    )?;
    vault.transact(
        0,
        vec![
            note("arco-graph:decisione/pubblica", AccessRing::Public),
            note("arco-graph:decisione/operativa", AccessRing::Operational),
        ],
    )?;
    vault.graph_put_batch(node(AccessRing::Operational))?;
    let head = vault.snapshot()?.revision();
    for ring in [AccessRing::Coordination, AccessRing::Secret] {
        refused(vault.transact(0, vec![note("arco-graph:x/y", ring)]), ring);
        // One refused document stops the whole transaction.
        refused(
            vault.transact(
                0,
                vec![
                    note("arco-graph:decisione/altra", AccessRing::Public),
                    note("arco-graph:x/z", ring),
                ],
            ),
            ring,
        );
        refused(vault.graph_put_batch(node(ring)), ring);
        refused(
            vault.fork_with_policy(
                0,
                "conflitto/x",
                "una versione in arrivo",
                Some(BranchPolicy {
                    ring,
                    scopes: vec![],
                }),
            ),
            ring,
        );
    }
    assert_eq!(vault.snapshot()?.revision(), head, "nothing was written");
    assert!(
        vault
            .snapshot()?
            .corpus_document("arco-graph:decisione/altra")?
            .is_none()
    );
    // A branch at Operational is fine, and it is where a conflict goes (S5).
    vault.fork_with_policy(
        0,
        "conflitto/arco-graph:decisione/operativa",
        "la versione in arrivo",
        Some(BranchPolicy {
            ring: AccessRing::Operational,
            scopes: vec![],
        }),
    )?;
    Ok(())
}

#[test]
fn a_shared_zone_does_not_open_above_operational() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for ring in [AccessRing::Coordination, AccessRing::Secret] {
        refused(
            Vault::open_with_options(dir.path(), PersistMode::Buffer, options(true, ring)),
            ring,
        );
    }
    // A vault with a Coordination branch opens as before, but not as a shared zone.
    let vault = Vault::open_with_options(
        dir.path(),
        PersistMode::Buffer,
        options(false, AccessRing::Secret),
    )?;
    vault.fork_with_policy(
        0,
        "riservato",
        "lavoro di coordinamento",
        Some(BranchPolicy {
            ring: AccessRing::Coordination,
            scopes: vec![],
        }),
    )?;
    vault.transact(0, vec![note("segreto", AccessRing::Secret)])?;
    drop(vault);
    refused(
        Vault::open_with_options(
            dir.path(),
            PersistMode::Buffer,
            options(true, AccessRing::Operational),
        ),
        AccessRing::Coordination,
    );
    let vault = Vault::open_with_options(
        dir.path(),
        PersistMode::Buffer,
        options(false, AccessRing::Secret),
    )?;
    let every_ring = ReadContext {
        max_ring: AccessRing::Secret,
        allowed_scopes: vec![],
    };
    assert!(
        vault
            .snapshot_for(0, None, &every_ring)?
            .corpus_document("segreto")?
            .is_some()
    );
    Ok(())
}

fn keyed(key: &str) -> GraphBatch {
    let mut batch = node(AccessRing::Public);
    batch.nodes[0].key = Some(key.into());
    batch
}

#[test]
fn a_shared_zone_refuses_keys_that_differ_only_by_case() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let zone = Vault::open_with_options(
        dir.path().join("zona"),
        PersistMode::Buffer,
        options(true, AccessRing::Operational),
    )?;
    zone.graph_put_batch(keyed("arco-graph:decisione/solo-rust"))?;
    let head = zone.snapshot()?.revision();
    for (keys, message) in [
        (
            vec!["arco-graph:decisione/Solo-Rust"],
            "in this shared zone",
        ),
        (
            vec!["arco-graph:decisione/una", "arco-graph:decisione/UNA"],
            "in this shared zone",
        ),
        (
            vec!["arco-graph:decisione/solo-rust"],
            "node key already used",
        ),
    ] {
        let mut batch = GraphBatch {
            nodes: vec![],
            edges: vec![],
        };
        for key in keys {
            batch.nodes.extend(keyed(key).nodes);
        }
        match zone.graph_put_batch(batch) {
            Err(Error::Invalid(text)) => assert!(text.contains(message), "{text}"),
            other => panic!("expected a refusal, got {other:?}"),
        }
    }
    assert_eq!(zone.snapshot()?.revision(), head, "nothing was written");
    zone.graph_put_batch(keyed("arco-graph:decisione/altra"))?;

    // Outside a shared zone two keys that differ by case stay two keys, as before.
    let vault = Vault::open_with_options(
        dir.path().join("operativa"),
        PersistMode::Buffer,
        options(false, AccessRing::Operational),
    )?;
    vault.graph_put_batch(keyed("arco-graph:decisione/solo-rust"))?;
    vault.graph_put_batch(keyed("arco-graph:decisione/Solo-Rust"))?;
    Ok(())
}

/// E-94e0b29d0a08: a vault that already holds something above Operational, documents, nodes or
/// an old revision in any branch, does not open as a shared zone, and names the first 20.
#[test]
fn a_vault_holding_anything_above_operational_does_not_open_as_a_shared_zone() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let open = |zone: bool, main: AccessRing| {
        Vault::open_with_options(dir.path(), PersistMode::Buffer, options(zone, main))
    };
    let vault = open(false, AccessRing::Secret)?;
    let writes = (0..25)
        .map(|n| note(&format!("riservato/{n:02}"), AccessRing::Secret))
        .collect();
    vault.transact(0, writes)?;
    vault.transact(0, vec![note("pubblico", AccessRing::Public)])?;
    drop(vault);
    match open(true, AccessRing::Operational).err() {
        Some(Error::SharedZoneHolds { count, names }) => {
            assert_eq!(count, 25);
            assert_eq!(names.len(), 20);
            assert_eq!(names[0], "riservato/00");
            assert!(names.iter().all(|name| name.starts_with("riservato/")));
        }
        other => panic!("expected the shared zone refusal, got {other:?}"),
    }

    // A node above Operational deleted long ago still keeps the vault out: its revision is there.
    let dir = tempfile::tempdir()?;
    let vault = Vault::open_with_options(
        dir.path(),
        PersistMode::Buffer,
        options(false, AccessRing::Secret),
    )?;
    let mut batch = keyed("arco-graph:segreto/vecchio");
    batch.nodes[0].access_ring = AccessRing::Coordination;
    let uid = vault.graph_put_batch(batch)?.nodes[0];
    vault.delete_node_on(0, uid)?;
    vault.graph_put_batch(keyed("arco-graph:decisione/nuova"))?;
    drop(vault);
    match Vault::open_with_options(
        dir.path(),
        PersistMode::Buffer,
        options(true, AccessRing::Operational),
    )
    .err()
    {
        Some(Error::SharedZoneHolds { count, names }) => {
            assert_eq!(
                (count, names),
                (1, vec!["arco-graph:segreto/vecchio".to_owned()])
            );
        }
        other => panic!("expected the shared zone refusal, got {other:?}"),
    }
    Ok(())
}
