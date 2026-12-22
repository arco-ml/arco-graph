//! G13: rebuild a vault entry by entry into a new database. Every key and value of every
//! keyspace is copied from one snapshot, so document keys, UIDs, revisions, history, branches
//! and sequences stay identical; only fjall's table layout changes, to the one of this version
//! (small index and filter blocks, G10). The copy is then read back and compared entry by entry
//! with the same snapshot.

use std::path::Path;
use std::time::Instant;

use fjall::{Database, PersistMode, Readable};
use serde::{Deserialize, Serialize};

use crate::storage::{Keyspaces, open_keyspaces};
use crate::{Error, Result, Vault, VaultOptions};

/// Bytes of keys and values in one write batch of the copy.
const BATCH_BYTES: usize = 32 << 20;

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct KeyspaceCopy {
    pub keyspace: String,
    pub entries: u64,
    pub key_bytes: u64,
    pub value_bytes: u64,
    /// BLAKE3 of every key and value in order, each with its length.
    pub blake3: String,
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct RebuildReport {
    pub keyspaces: Vec<KeyspaceCopy>,
    /// True when the copy has every entry of the source and nothing else.
    pub ok: bool,
    /// The first difference the comparison found, with its keyspace and key (hex).
    pub difference: Option<String>,
    pub copy_millis: u64,
    pub compare_millis: u64,
}

impl Vault {
    /// Copy every entry of this vault into a new database at `destination`, which must not
    /// exist, then compare the copy with the source entry by entry. `options` sets how the new
    /// keyspaces are created (blob compression) and the block cache of the copy.
    pub fn rebuild_into(
        &self,
        destination: &Path,
        options: &VaultOptions,
    ) -> Result<RebuildReport> {
        if destination.exists() {
            return Err(Error::Invalid("the rebuild destination must not exist"));
        }
        let mut names: Vec<_> = self.keys.keys().copied().collect();
        names.sort_unstable();
        if self
            .db
            .list_keyspace_names()
            .iter()
            .any(|name| !names.contains(&name.as_ref()))
        {
            return Err(Error::Invalid(
                "the vault has a keyspace this version does not know: not rebuilt",
            ));
        }
        let snapshot = self.db.snapshot();
        let target = Database::builder(destination)
            .cache_size(options.block_cache_bytes.max(1))
            .open()?;
        let target_keys = open_keyspaces(&target, options.compress_blobs)?;

        let start = Instant::now();
        let mut report = RebuildReport::default();
        for name in &names {
            let mut copy = KeyspaceCopy {
                keyspace: (*name).into(),
                ..KeyspaceCopy::default()
            };
            let mut batch = target.batch().durability(None);
            let mut pending = 0;
            let mut digest = blake3::Hasher::new();
            for entry in snapshot.iter(&self.keys[name]) {
                let (key, value) = entry.into_inner()?;
                copy.entries += 1;
                for part in [&key, &value] {
                    digest.update(&(part.len() as u64).to_le_bytes());
                    digest.update(part);
                }
                copy.key_bytes += key.len() as u64;
                copy.value_bytes += value.len() as u64;
                pending += key.len() + value.len();
                batch.insert(&target_keys[name], key, value);
                if pending >= BATCH_BYTES {
                    batch.commit()?;
                    batch = target.batch().durability(None);
                    pending = 0;
                }
            }
            batch.commit()?;
            copy.blake3 = digest.finalize().to_hex().to_string();
            report.keyspaces.push(copy);
        }
        target.persist(PersistMode::SyncAll)?;
        report.copy_millis = start.elapsed().as_millis() as u64;

        let start = Instant::now();
        report.difference = difference(
            &snapshot,
            &self.keys,
            &target.snapshot(),
            &target_keys,
            &names,
        );
        report.compare_millis = start.elapsed().as_millis() as u64;
        report.ok = report.difference.is_none();
        Ok(report)
    }
}

/// The first entry where the copy differs from the source, keyspace by keyspace in key order.
fn difference(
    source: &fjall::Snapshot,
    source_keys: &Keyspaces,
    copy: &fjall::Snapshot,
    copy_keys: &Keyspaces,
    names: &[&'static str],
) -> Option<String> {
    let pair = |entry: Option<fjall::Guard>| {
        entry.map(|entry| entry.into_inner().map(|(k, v)| (k.to_vec(), v.to_vec())))
    };
    names.iter().find_map(|name| {
        let mut left = source.iter(&source_keys[name]);
        let mut right = copy.iter(&copy_keys[name]);
        loop {
            match (pair(left.next()), pair(right.next())) {
                (None, None) => return None,
                (Some(Err(error)), _) | (_, Some(Err(error))) => {
                    return Some(format!("{name}: read error {error:?}"));
                }
                (Some(Ok((key, _))), None) => {
                    return Some(format!("{name}: missing in the copy at key {}", hex(&key)));
                }
                (None, Some(Ok((key, _)))) => {
                    return Some(format!("{name}: extra in the copy at key {}", hex(&key)));
                }
                (Some(Ok(a)), Some(Ok(b))) if a != b => {
                    return Some(match a.0.cmp(&b.0) {
                        std::cmp::Ordering::Less => {
                            format!("{name}: missing in the copy at key {}", hex(&a.0))
                        }
                        std::cmp::Ordering::Greater => {
                            format!("{name}: extra in the copy at key {}", hex(&b.0))
                        }
                        std::cmp::Ordering::Equal => {
                            format!("{name}: different value at key {}", hex(&a.0))
                        }
                    });
                }
                _ => {}
            }
        }
    })
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use arco_proto::AccessRing;

    use super::*;
    use crate::{CorpusInput, DocumentFields, DocumentWrite, Entity, FieldValue, PersistMode};

    fn task(name: &str, state: &str, original: Vec<u8>) -> DocumentWrite {
        DocumentWrite {
            fields: Some(DocumentFields {
                subject: Entity {
                    kind: "task".into(),
                    name: name.into(),
                },
                fields: BTreeMap::from([("stato".into(), FieldValue::Text(state.into()))]),
            }),
            ..DocumentWrite::new(CorpusInput {
                key: format!("plan/task/{name}"),
                title: format!("{name} {state}"),
                original,
                ring: AccessRing::Public,
                scope: 0,
                segments: vec![],
                claims: vec![],
            })
        }
    }

    /// A vault with history: two versions of E-1, a large original, a numbered document.
    fn source(dir: &Path) -> Result<Vault> {
        let vault = Vault::open(dir, PersistMode::Buffer)?;
        vault.index_fields(&["stato".into()])?;
        vault.transact(0, vec![task("E-1", "aperto", b"uno".to_vec())])?;
        vault.transact(
            0,
            vec![
                task("E-1", "chiuso", b"uno chiuso".to_vec()),
                task("E-2", "aperto", vec![b'x'; 8 << 10]),
            ],
        )?;
        let mut numbered = task("riga", "aperto", b"riga".to_vec());
        numbered.sequence = Some("plan/registro".into());
        numbered.input.key = "plan/registro/{n}".into();
        vault.transact(0, vec![numbered])?;
        Ok(vault)
    }

    fn summary(vault: &Vault, revision: Option<RevSeqAlias>) -> Result<Vec<String>> {
        let snapshot = vault.snapshot_on(0, revision)?;
        let mut out = Vec::new();
        for key in ["plan/task/E-1", "plan/task/E-2", "plan/registro/1"] {
            out.push(match snapshot.corpus_document(key)? {
                Some(d) => format!("{} {} uid {} rev {}", d.key, d.title, d.uid, d.revision),
                None => format!("{key} absent"),
            });
        }
        Ok(out)
    }

    type RevSeqAlias = arco_proto::RevSeq;

    #[test]
    fn a_rebuilt_vault_has_the_same_entries_history_and_uids() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let vault = source(&dir.path().join("vecchio"))?;
        let destination = dir.path().join("nuovo");
        let report = vault.rebuild_into(&destination, &VaultOptions::default())?;
        assert!(report.ok, "{:?}", report.difference);
        let check = vault.verify_storage()?;
        let entries = |name: &str| {
            check
                .keyspaces
                .iter()
                .find(|k| k.keyspace == name)
                .map(|k| k.entries)
        };
        for copy in &report.keyspaces {
            assert_eq!(
                Some(copy.entries),
                entries(&copy.keyspace),
                "{}",
                copy.keyspace
            );
        }
        let head = summary(&vault, None)?;
        let first = summary(&vault, Some(1))?;
        drop(vault);
        let rebuilt = Vault::open(&destination, PersistMode::Buffer)?;
        assert!(rebuilt.verify_storage()?.ok);
        assert_eq!(summary(&rebuilt, None)?, head);
        assert_eq!(summary(&rebuilt, Some(1))?, first);
        assert!(first[0].contains("E-1 aperto"), "{first:?}");
        assert!(head[0].contains("E-1 chiuso"), "{head:?}");
        assert!(head[2].contains("plan/registro/1"), "{head:?}");
        // The next number of the sequence follows on, as in the source.
        let mut numbered = task("riga2", "aperto", b"riga2".to_vec());
        numbered.sequence = Some("plan/registro".into());
        numbered.input.key = "plan/registro/{n}".into();
        let written = rebuilt.transact(0, vec![numbered])?;
        assert_eq!(written[0].number, Some(("plan/registro".into(), 2)));
        Ok(())
    }

    #[test]
    fn a_rebuild_refuses_a_destination_that_exists() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let vault = source(&dir.path().join("vecchio"))?;
        let destination = dir.path().join("nuovo");
        std::fs::create_dir(&destination)?;
        let error = vault
            .rebuild_into(&destination, &VaultOptions::default())
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            Error::Invalid("the rebuild destination must not exist").to_string()
        );
        assert_eq!(std::fs::read_dir(&destination)?.count(), 0);
        Ok(())
    }

    /// The comparison sees a missing, an extra and a changed entry.
    #[test]
    fn the_comparison_sees_every_kind_of_difference() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let vault = source(&dir.path().join("vecchio"))?;
        let destination = dir.path().join("nuovo");
        assert!(
            vault
                .rebuild_into(&destination, &VaultOptions::default())?
                .ok
        );
        let mut names: Vec<_> = vault.keys.keys().copied().collect();
        names.sort_unstable();
        let copy = Database::builder(&destination).open()?;
        let copy_keys = open_keyspaces(&copy, true)?;
        let compare = || {
            difference(
                &vault.db.snapshot(),
                &vault.keys,
                &copy.snapshot(),
                &copy_keys,
                &names,
            )
        };
        assert_eq!(compare(), None);
        let corpus = &copy_keys[crate::storage::CORPUS];
        let (key, value) = copy.snapshot().iter(corpus).next().unwrap().into_inner()?;

        corpus.remove(key.clone())?;
        assert!(
            compare().unwrap().starts_with("ks_corpus: "),
            "{:?}",
            compare()
        );
        let mut changed = value.to_vec();
        changed.push(0);
        corpus.insert(key.clone(), changed)?;
        assert!(
            compare().unwrap().contains("different value"),
            "{:?}",
            compare()
        );
        corpus.insert(key.clone(), value)?;
        assert_eq!(compare(), None);
        copy_keys[crate::storage::META].insert("graph-01 extra", b"x".to_vec())?;
        assert!(
            compare().unwrap().contains("ks_meta: extra"),
            "{:?}",
            compare()
        );
        Ok(())
    }
}
