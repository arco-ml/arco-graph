use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use arco_core::{PersistMode, Vault};

#[test]
fn forced_process_stop_recovers_whole_batches() {
    for (argument, mode) in [
        ("sync-all", PersistMode::SyncAll),
        ("sync-data", PersistMode::SyncData),
    ] {
        let folder = tempfile::tempdir().unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_arco-bench"))
            .arg("--crash-worker")
            .arg(folder.path())
            .arg(argument)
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
        assert_eq!(ack.unwrap().unwrap(), "ack 1 1");
        assert_eq!(pending.unwrap().unwrap(), "pending");
        kill.unwrap();
        assert!(!stopped.success());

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
