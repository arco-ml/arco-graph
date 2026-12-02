use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use arco_core::{PersistMode, Vault};
use arco_proto::{EdgeProperties, GraphBatch, NewNode};

fn stop_after_ack(worker: &str, path: &Path, mode: &str, expected_ack: &str) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_arco-bench"))
        .arg(worker)
        .arg(path)
        .arg(mode)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let ack = rx.recv_timeout(Duration::from_secs(15));
    let pending = rx.recv_timeout(Duration::from_secs(15));
    let kill = child.kill();
    let stopped = child.wait().unwrap();
    reader.join().unwrap();
    assert_eq!(ack.unwrap().unwrap(), expected_ack);
    assert_eq!(pending.unwrap().unwrap(), "pending");
    kill.unwrap();
    assert!(!stopped.success());
    #[cfg(unix)]
    assert_eq!(
        std::os::unix::process::ExitStatusExt::signal(&stopped),
        Some(9)
    );
}

#[test]
fn forced_process_stop_recovers_whole_batches() {
    for (argument, mode) in [
        ("sync-all", PersistMode::SyncAll),
        ("sync-data", PersistMode::SyncData),
    ] {
        let folder = tempfile::tempdir().unwrap();
        stop_after_ack("--crash-worker", folder.path(), argument, "ack 1 1");

        let vault = Vault::open(folder.path(), mode).unwrap();
        let snapshot = vault.snapshot().unwrap();
        assert_eq!(
            snapshot.original(1).unwrap().as_deref(),
            Some(b"confirmed".as_slice())
        );
        let arcs = snapshot.outgoing(1, "mentions").unwrap();
        assert_eq!(arcs.len(), snapshot.revision() - 1);
        assert_eq!(snapshot.visible_mask().unwrap().len(), snapshot.revision());
        for (index, uid) in arcs.into_iter().enumerate() {
            assert_eq!(uid, index as u64 + 2);
            assert!(snapshot.incoming(uid, "mentions").unwrap().contains(1));
            assert_eq!(
                snapshot.original(uid).unwrap(),
                Some(vec![index as u8; 16 * 1024])
            );
        }
    }
}

fn in_committed_fanout(source: u64, target: u64) -> bool {
    source == 1 || (target - 257) % 2 == (source - 2) % 2
}

#[test]
fn forced_process_stop_recovers_whole_compact_fanouts() {
    for (argument, mode) in [
        ("sync-all", PersistMode::SyncAll),
        ("sync-data", PersistMode::SyncData),
    ] {
        let folder = tempfile::tempdir().unwrap();
        stop_after_ack("--crash-worker-fanout", folder.path(), argument, "ack 3 2");
        let vault = Vault::open(folder.path(), mode).unwrap();
        let head = vault.snapshot().unwrap();
        let targets = 257..=1280;
        // Revision 1 holds the endpoints. Every later revision publishes exactly
        // one entire fanout, in source UID order. Dense and sparse groups are acknowledged.
        assert!((3..=257).contains(&head.revision()));
        for rev in 1..=head.revision() {
            let view = vault.snapshot_on(0, Some(rev)).unwrap();
            let count = rev - 1;
            assert_eq!(view.revision(), rev);
            assert_eq!(view.visible_mask().unwrap().len(), 1280);
            for source in 1..=256 {
                let arcs = view.outgoing(source, "feeds").unwrap();
                if source <= count {
                    assert!(
                        arcs.iter()
                            .eq(targets.clone().filter(|&t| in_committed_fanout(source, t)))
                    );
                } else {
                    assert!(arcs.is_empty());
                }
            }
            for target in targets.clone() {
                let sources = view.incoming(target, "feeds").unwrap();
                assert!(
                    sources
                        .iter()
                        .eq((1..=count).filter(|&source| in_committed_fanout(source, target)))
                );
                if count != 0 {
                    assert_eq!(
                        view.edge_properties(count, "feeds", target).unwrap(),
                        in_committed_fanout(count, target).then(EdgeProperties::default)
                    );
                }
                if count < 256 {
                    assert_eq!(
                        view.edge_properties(count + 1, "feeds", target).unwrap(),
                        None
                    );
                }
            }
        }
        // Check metadata enumeration independently of the two adjacency indices.
        let recovered = head.native_snapshot().unwrap();
        let expected = (1..head.revision()).flat_map(|source| {
            targets
                .clone()
                .filter(move |&target| in_committed_fanout(source, target))
                .map(move |target| (source, target))
        });
        assert!(
            recovered
                .edges
                .iter()
                .map(|edge| {
                    assert_eq!(edge.predicate, "feeds");
                    assert!(edge.citation.is_none());
                    (edge.source, edge.target)
                })
                .eq(expected)
        );
        // Advancing the recovered head must not reveal unpublished records
        // from the interrupted fanout under its would-be revision.
        let next = vault
            .graph_put_batch(GraphBatch {
                nodes: vec![NewNode::public("endpoint", b"after restart")],
                edges: vec![],
            })
            .unwrap();
        assert_eq!(next.revision, head.revision() + 1);
        assert_eq!(next.nodes, [1281]);
        let reopened = vault.snapshot().unwrap();
        assert_eq!(
            reopened.native_snapshot().unwrap().edges.len(),
            recovered.edges.len()
        );
        for target in targets {
            assert!(
                reopened
                    .incoming(target, "feeds")
                    .unwrap()
                    .iter()
                    .eq((1..head.revision()).filter(|&source| in_committed_fanout(source, target)))
            );
        }
    }
}
