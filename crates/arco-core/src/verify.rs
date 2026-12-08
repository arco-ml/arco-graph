//! Full read of a vault's storage: every key and value of every keyspace, with the originals
//! decoded and checked against their BLAKE3 identity. A block that fails its checksum is
//! reported with its keyspace and the last key read before it, instead of stopping at the
//! first error, so a damaged vault can be told apart from a failed read.

use std::time::Instant;

use fjall::Readable;
use serde::Serialize;

use crate::storage::{BLOBS, PACKED};
use crate::{Result, Vault};

#[derive(Debug, Default, Clone, Serialize)]
pub struct KeyspaceCheck {
    pub keyspace: String,
    pub entries: u64,
    pub key_bytes: u64,
    pub value_bytes: u64,
    /// Originals whose bytes do not match their BLAKE3 key (ks_blobs and ks_blobs_packed only).
    pub bad_originals: u64,
    /// The read error, with the last key read before it (hex), if the scan stopped early.
    pub error: Option<String>,
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct StorageCheck {
    pub keyspaces: Vec<KeyspaceCheck>,
    pub ok: bool,
    pub millis: u64,
}

impl Vault {
    /// Read every entry of every keyspace from one snapshot. Safe beside readers and writers.
    pub fn verify_storage(&self) -> Result<StorageCheck> {
        let start = Instant::now();
        let snapshot = self.db.snapshot();
        let mut names: Vec<_> = self.keys.keys().copied().collect();
        names.sort_unstable();
        let mut report = StorageCheck {
            ok: true,
            ..StorageCheck::default()
        };
        for name in names {
            let mut check = KeyspaceCheck {
                keyspace: name.into(),
                ..KeyspaceCheck::default()
            };
            let mut last: Vec<u8> = Vec::new();
            for entry in snapshot.iter(&self.keys[name]) {
                let (key, value) = match entry.into_inner() {
                    Ok(pair) => pair,
                    Err(error) => {
                        check.error = Some(format!("{error:?} after key {}", hex(&last)));
                        break;
                    }
                };
                check.entries += 1;
                check.key_bytes += key.len() as u64;
                check.value_bytes += value.len() as u64;
                if name == BLOBS || name == PACKED {
                    let good = <[u8; 32]>::try_from(key.as_ref()).is_ok_and(|id| {
                        if name == BLOBS {
                            crate::packed::unpack_record(&value, &id).is_ok()
                        } else {
                            crate::packed::decode(&value, &id).is_ok()
                        }
                    });
                    check.bad_originals += u64::from(!good);
                }
                last = key.to_vec();
            }
            report.ok &= check.error.is_none() && check.bad_originals == 0;
            report.keyspaces.push(check);
        }
        report.millis = start.elapsed().as_millis() as u64;
        Ok(report)
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use arco_proto::{GraphBatch, NewNode};
    use fjall::PersistMode;

    use crate::Vault;

    #[test]
    fn a_healthy_vault_reads_back_completely() {
        let folder = tempfile::tempdir().unwrap();
        let vault = Vault::open(folder.path(), PersistMode::Buffer).unwrap();
        vault
            .graph_put_batch(GraphBatch {
                nodes: vec![NewNode::public("artifact", b"ciao".as_slice())],
                edges: vec![],
            })
            .unwrap();
        vault
            .pack_originals(crate::codec::Codec::Brotli { quality: 5 }, 10, 1)
            .unwrap();
        let report = vault.verify_storage().unwrap();
        assert!(report.ok, "{report:?}");
        let packed = report
            .keyspaces
            .iter()
            .find(|check| check.keyspace == "ks_blobs_packed")
            .unwrap();
        assert_eq!((packed.entries, packed.bad_originals), (1, 0));
    }
}
