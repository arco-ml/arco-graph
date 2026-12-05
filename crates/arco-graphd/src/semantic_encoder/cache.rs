//! Private worker protocol. Every cache key is derived here from an index
//! into the caller's authorized passage list; the worker cannot submit a key.
use std::collections::{BTreeMap, BTreeSet};

use arco_core::{MAX_EMBEDDING_BYTES, PassageEmbeddingCache, Vault};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::json;

use crate::Result;

const BLOCK: usize = 64;

pub(super) struct CacheExchange<'a> {
    vault: &'a Vault,
    passages: &'a [&'a str],
    cache: Option<PassageEmbeddingCache>,
    unavailable: bool,
    model: Option<([u8; 32], usize)>,
    looked_up: BTreeSet<usize>,
    writable: BTreeMap<usize, [u8; 32]>,
}

impl<'a> CacheExchange<'a> {
    pub(super) fn new(vault: &'a Vault, passages: &'a [&'a str]) -> Self {
        Self {
            vault,
            passages,
            cache: None,
            unavailable: false,
            model: None,
            looked_up: BTreeSet::new(),
            writable: BTreeMap::new(),
        }
    }

    fn storage_failed(&mut self) {
        self.unavailable = true;
        self.cache = None;
        // The authorized passages can still be ranked from the original text.
        eprintln!("local C1 vector storage unavailable; serving this request from memory");
    }

    pub(super) fn lookup(
        &mut self,
        namespace: &str,
        dimension: usize,
        positions: &[usize],
        control_limit: usize,
    ) -> Result<(Vec<u8>, usize)> {
        if positions.is_empty()
            || positions.len() > BLOCK
            || !(1..=MAX_EMBEDDING_BYTES / 4).contains(&dimension)
        {
            return Err("invalid C1 cache lookup dimensions".into());
        }
        let fingerprint = *blake3::Hash::from_hex(namespace)?.as_bytes();
        if self.model.is_some_and(|id| id != (fingerprint, dimension)) {
            return Err("C1 model changed during inference".into());
        }
        self.model = Some((fingerprint, dimension));
        self.writable.clear();
        let mut keys = Vec::with_capacity(positions.len());
        for &position in positions {
            let passage = self
                .passages
                .get(position)
                .ok_or("C1 cache lookup outside the visible bank")?;
            if !self.looked_up.insert(position) {
                return Err("repeated C1 cache lookup".into());
            }
            keys.push(*blake3::hash(passage.as_bytes()).as_bytes());
        }
        if self.cache.is_none() && !self.unavailable {
            match self.vault.passage_embedding_cache() {
                Ok(handle) => self.cache = Some(handle),
                Err(_) => self.storage_failed(),
            }
        }
        let records = match &self.cache {
            Some(handle) => match handle.get(&fingerprint, &keys) {
                Ok(records) => records,
                Err(_) => {
                    self.storage_failed();
                    vec![None; positions.len()]
                }
            },
            None => vec![None; positions.len()],
        };
        let mut rows = Vec::with_capacity(positions.len());
        for ((&position, key), record) in positions.iter().zip(keys).zip(records) {
            self.writable.insert(position, key);
            rows.push(match record {
                Some(row) if normalized_vector(&row, dimension) => Some(STANDARD.encode(row)),
                _ => None,
            });
        }
        // The worker can replace a row rejected by its own dtype or norm checks.
        let max_reply = control_limit + positions.len() * (encoded_width(dimension) + 32);
        Ok((serde_json::to_vec(&json!({"rows":rows}))?, max_reply))
    }

    pub(super) fn store(&mut self, rows: Vec<(usize, String)>) -> Result<()> {
        let (fingerprint, dimension) = self.model.ok_or("C1 cache store without lookup")?;
        if rows.is_empty() || rows.len() > self.writable.len() {
            return Err("C1 cache store does not match the previous lookup".into());
        }
        let mut entries = Vec::with_capacity(rows.len());
        for (position, encoded) in rows {
            let key = self
                .writable
                .remove(&position)
                .ok_or("unrequested C1 cache write")?;
            if encoded.len() != encoded_width(dimension) {
                return Err("invalid C1 vector length".into());
            }
            let bytes = STANDARD.decode(encoded)?;
            if !normalized_vector(&bytes, dimension) {
                return Err("invalid normalized C1 vector".into());
            }
            entries.push((key, bytes));
        }
        self.writable.clear();
        if let Some(handle) = &self.cache
            && handle.put(&fingerprint, &entries).is_err()
        {
            self.storage_failed();
        }
        Ok(())
    }
}

fn encoded_width(dimension: usize) -> usize {
    (dimension * 4).div_ceil(3) * 4
}

fn normalized_vector(bytes: &[u8], dimension: usize) -> bool {
    if bytes.len() != dimension * 4 {
        return false;
    }
    let norm_squared: f64 = bytes
        .chunks_exact(4)
        .map(|p| {
            let value = f64::from(f32::from_le_bytes(
                p.try_into().expect("four-byte component"),
            ));
            value * value
        })
        .sum();
    (norm_squared - 1.0).abs() <= 0.001
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encoded(values: &[f32]) -> String {
        STANDARD.encode(
            values
                .iter()
                .flat_map(|x| x.to_le_bytes())
                .collect::<Vec<_>>(),
        )
    }

    #[test]
    fn cache_messages_cannot_address_another_passage_or_publish_a_partial_invalid_block() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::open(dir.path(), arco_core::PersistMode::Buffer).unwrap();
        let passages = ["public", "another visible passage"];
        let namespace = "3b".repeat(32);
        for bad in [
            vec![(2, encoded(&[1., 0.]))],
            vec![(0, encoded(&[0., 1.])), (1, encoded(&[f32::NAN, 0.]))],
            vec![(0, encoded(&[0., 1.])), (0, encoded(&[1., 0.]))],
        ] {
            let mut session = CacheExchange::new(&vault, &passages);
            let (response, _) = session.lookup(&namespace, 2, &[0, 1], 4096).unwrap();
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&response).unwrap(),
                json!({"rows":[null,null]})
            );
            assert!(session.store(bad).is_err());
        }
        let mut session = CacheExchange::new(&vault, &passages);
        assert!(session.lookup(&namespace, 2, &[2], 4096).is_err());
        let mut session = CacheExchange::new(&vault, &passages);
        session.lookup(&namespace, 2, &[0], 4096).unwrap();
        assert!(session.lookup(&"77".repeat(32), 2, &[1], 4096).is_err());
        assert!(session.lookup(&namespace, 2, &[0], 4096).is_err());
        session.lookup(&namespace, 2, &[1], 4096).unwrap();
        assert!(session.store(vec![(0, encoded(&[1., 0.]))]).is_err());
    }

    #[test]
    fn identical_visible_text_reuses_vectors_but_model_changes_and_new_texts_miss() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::open(dir.path(), arco_core::PersistMode::Buffer).unwrap();
        let namespace = "ee".repeat(32);
        let north = encoded(&[0., 1.]);
        let mut session = CacheExchange::new(&vault, &["first", "secret"]);
        session.lookup(&namespace, 2, &[0, 1], 4096).unwrap();
        session
            .store(vec![(1, encoded(&[1., 0.])), (0, north.clone())])
            .unwrap();
        let public = ["new text", "first"];
        let mut session = CacheExchange::new(&vault, &public);
        let (reply, _) = session.lookup(&namespace, 2, &[1, 0], 4096).unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&reply).unwrap(),
            json!({"rows":[north,null]})
        );
        let mut session = CacheExchange::new(&vault, &public);
        let (reply, _) = session.lookup(&"00".repeat(32), 2, &[0, 1], 4096).unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&reply).unwrap(),
            json!({"rows":[null,null]})
        );
        assert_eq!(vault.snapshot().unwrap().revision(), 0);
    }
}
