//! K5: machine-local alignment digests in the operational vault. Not nodes, portable data,
//! export syntax or a graph revision. The caller is a trusted management operation.
use crate::storage::META;
use crate::{Error, Result, Vault};
use fjall::Readable;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub type KnowledgeAlignment = BTreeMap<String, [u8; 32]>;

/// A portable citation intent, without a local UID or branch/revision number.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnowledgeCitation {
    pub document: String,
    pub first: u32,
    pub last: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blake3: Option<[u8; 32]>,
}

/// An outgoing relation not yet materialized in the shared graph. All identities
/// are logical keys, not filesystem paths. Parsing E1/E2 belongs to the caller.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KnowledgeReference {
    pub source: String,
    pub predicate: String,
    pub target: String,
    pub properties: arco_proto::EdgeProperties,
    pub citation: Option<KnowledgeCitation>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct KnowledgeState {
    pub alignment: KnowledgeAlignment,
    pub references: Vec<KnowledgeReference>,
}

fn references_key(project: &str) -> Result<String> {
    key(project)?;
    Ok(format!("knowledge_references_v1/{project}"))
}

fn validate_references(references: &[KnowledgeReference]) -> Result<()> {
    let mut triples = BTreeSet::new();
    for relation in references {
        if relation.source.trim().is_empty()
            || relation.target.trim().is_empty()
            || relation.predicate.trim().is_empty()
            || relation.predicate.len() >= u16::MAX as usize
        {
            return Err(Error::Invalid(
                "knowledge reference needs source, predicate and target keys",
            ));
        }
        if !triples.insert((&relation.source, &relation.predicate, &relation.target)) {
            return Err(Error::Invalid("duplicate knowledge reference"));
        }
        crate::validate_edge_properties(&relation.properties, relation.citation.is_some())?;
        if let Some(c) = &relation.citation
            && (c.document.trim().is_empty() || c.first == 0 || c.last < c.first)
        {
            return Err(Error::Invalid("invalid knowledge citation"));
        }
    }
    Ok(())
}

fn key(project: &str) -> Result<String> {
    if !crate::node_keys::label(project) {
        return Err(Error::Invalid("knowledge alignment needs a project label"));
    }
    Ok(format!("knowledge_alignment_v1/{project}"))
}

impl Vault {
    /// One readonly snapshot for the base and pending relations. Missing data is
    /// empty; reading never initializes META. Reserved to an operational vault.
    pub fn knowledge_state(&self, project: &str) -> Result<KnowledgeState> {
        if self.ring_ceiling.is_some() {
            return Err(Error::Invalid(
                "knowledge alignment belongs in the operational vault",
            ));
        }
        let snapshot = self.db.snapshot();
        let alignment = match snapshot.get(&self.keys[META], key(project)?)? {
            Some(bytes) => serde_json::from_slice(&bytes)
                .map_err(|_| Error::Corrupt("invalid knowledge alignment"))?,
            None => BTreeMap::new(),
        };
        let references = match snapshot.get(&self.keys[META], references_key(project)?)? {
            Some(bytes) => serde_json::from_slice(&bytes)
                .map_err(|_| Error::Corrupt("invalid knowledge references"))?,
            None => vec![],
        };
        validate_references(&references)
            .map_err(|_| Error::Corrupt("invalid knowledge references"))?;
        Ok(KnowledgeState {
            alignment,
            references,
        })
    }

    /// Compare the entire observed state and publish both series in one batch.
    /// No graph revision/UID/sequence is consumed. Legacy base-only readers keep
    /// reading their original series; a concurrent legacy writer also invalidates CAS.
    pub fn confirm_knowledge_state(
        &self,
        project: &str,
        expected: &KnowledgeState,
        next: &KnowledgeState,
    ) -> Result<bool> {
        validate_references(&next.references)?;
        let _turn = self.writer.lock()?;
        if &self.knowledge_state(project)? != expected {
            return Err(Error::Invalid("knowledge state changed since comparison"));
        }
        if expected == next {
            return Ok(false);
        }
        let mut batch = self.db.batch().durability(Some(self.durability));
        if expected.alignment != next.alignment {
            let bytes = serde_json::to_vec(&next.alignment)
                .map_err(|_| Error::Invalid("invalid knowledge alignment"))?;
            batch.insert(&self.keys[META], key(project)?, bytes);
        }
        if expected.references != next.references {
            let bytes = serde_json::to_vec(&next.references)
                .map_err(|_| Error::Invalid("invalid knowledge references"))?;
            batch.insert(&self.keys[META], references_key(project)?, bytes);
        }
        batch.commit()?;
        Ok(true)
    }

    /// Read only: a missing alignment is empty, with no initialization write. This data must
    /// live in the operational vault (S1), never in a shared zone.
    pub fn knowledge_alignment(&self, project: &str) -> Result<KnowledgeAlignment> {
        if self.ring_ceiling.is_some() {
            return Err(Error::Invalid(
                "knowledge alignment belongs in the operational vault",
            ));
        }
        match self.db.snapshot().get(&self.keys[META], key(project)?)? {
            Some(bytes) => serde_json::from_slice(&bytes)
                .map_err(|_| Error::Corrupt("invalid knowledge alignment")),
            None => Ok(BTreeMap::new()),
        }
    }

    /// Confirm only the base observed by the comparison. A concurrent confirmer cannot be
    /// overwritten. No graph counters/revisions are consumed, even when the map changes.
    pub fn confirm_knowledge_alignment(
        &self,
        project: &str,
        expected: &KnowledgeAlignment,
        next: &KnowledgeAlignment,
    ) -> Result<bool> {
        let _turn = self.writer.lock()?;
        if &self.knowledge_alignment(project)? != expected {
            return Err(Error::Invalid(
                "knowledge alignment changed since comparison",
            ));
        }
        if expected == next {
            return Ok(false);
        }
        let bytes =
            serde_json::to_vec(next).map_err(|_| Error::Invalid("invalid knowledge alignment"))?;
        let mut batch = self.db.batch().durability(Some(self.durability));
        batch.insert(&self.keys[META], key(project)?, bytes);
        batch.commit()?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PersistMode, VaultOptions};

    fn storage_digest(v: &Vault) -> [u8; 32] {
        let snapshot = v.db.snapshot();
        let mut keys: Vec<_> = v.keys.keys().copied().collect();
        keys.sort_unstable();
        let mut hash = blake3::Hasher::new();
        for space in keys {
            hash.update(space.as_bytes());
            for entry in snapshot.iter(&v.keys[space]) {
                let (key, value) = entry.into_inner().unwrap();
                hash.update(&(key.len() as u64).to_le_bytes());
                hash.update(&key);
                hash.update(&(value.len() as u64).to_le_bytes());
                hash.update(&value);
            }
        }
        *hash.finalize().as_bytes()
    }

    #[test]
    fn alignment_is_local_reopenable_and_compare_and_swap_does_not_consume_a_revision() {
        let root = tempfile::tempdir().unwrap();
        let empty = BTreeMap::new();
        let first = BTreeMap::from([("p:nota/a".into(), [1; 32])]);
        let second = BTreeMap::from([("p:nota/a".into(), [2; 32])]);
        {
            let v = Vault::open(root.path().join("op"), PersistMode::Buffer).unwrap();
            let revision = v.snapshot().unwrap().revision();
            let before = v.verify_storage().unwrap();
            let digest_before = storage_digest(&v);
            assert_eq!(v.knowledge_alignment("p").unwrap(), empty);
            assert_eq!(
                digest_before,
                storage_digest(&v),
                "a missing base is read without a single storage write"
            );
            let after = v.verify_storage().unwrap();
            assert_eq!(
                before.keyspaces.iter().map(|k| k.entries).sum::<u64>(),
                after.keyspaces.iter().map(|k| k.entries).sum::<u64>()
            );
            assert!(v.confirm_knowledge_alignment("p", &empty, &first).unwrap());
            let digest_confirmed = storage_digest(&v);
            assert!(!v.confirm_knowledge_alignment("p", &first, &first).unwrap());
            assert!(v.confirm_knowledge_alignment("p", &empty, &second).is_err());
            assert_eq!(v.knowledge_alignment("p").unwrap(), first);
            assert_eq!(
                digest_confirmed,
                storage_digest(&v),
                "equal retry and stale CAS write nothing"
            );
            assert_eq!(v.snapshot().unwrap().revision(), revision);
            v.flush().unwrap();
        }
        let v = Vault::open(root.path().join("op"), PersistMode::Buffer).unwrap();
        assert_eq!(v.knowledge_alignment("p").unwrap(), first);
        let shared = Vault::open_with_options(
            root.path().join("shared"),
            PersistMode::Buffer,
            VaultOptions {
                shared_zone: true,
                ..VaultOptions::default()
            },
        )
        .unwrap();
        assert!(shared.knowledge_alignment("p").is_err());
        assert!(
            shared
                .confirm_knowledge_alignment("p", &empty, &first)
                .is_err()
        );
    }
}
