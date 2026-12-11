//! The semantic view of one vault: a vector for every visible passage, kept in memory for the
//! view ranked last and in the vault's vector cache, and the cosine ranking of a question.
//!
//! The vectors come from an [`Encode`]r; every rule about which texts are encoded, how vectors
//! are checked, stored and ranked lives here, whatever tool produced them.
use std::collections::HashMap;
use std::time::Instant;

use arco_core::{MAX_EMBEDDING_BATCH, MAX_EMBEDDING_BYTES, PassageEmbeddingCache, Vault};

use crate::Result;

/// Whether a text is a question or a passage: E5-like models encode them differently.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Query,
    Passage,
}

impl Kind {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Query => "query",
            Self::Passage => "passage",
        }
    }
}

/// Something that turns texts into vectors of a fixed dimension.
pub(crate) trait Encode {
    fn dimension(&self) -> usize;
    /// Identity of everything that determines the vectors; namespace of the vault cache.
    fn namespace(&self) -> [u8; 32];
    /// One vector per text, in order, before `deadline`. The view checks every vector.
    fn encode(&mut self, kind: Kind, texts: &[&str], deadline: Instant) -> Result<Vec<Vec<f32>>>;
}

/// Vectors of the view ranked last: one row per distinct text and the row of every position.
#[derive(Default)]
pub(crate) struct View {
    keys: Vec<[u8; 32]>,
    rows: HashMap<[u8; 32], usize>,
    vectors: Vec<f32>,
    occurrences: Vec<usize>,
    namespace: Option<[u8; 32]>,
}

pub(crate) fn valid_dimension(dimension: usize) -> bool {
    (1..=MAX_EMBEDDING_BYTES / 4).contains(&dimension)
}

/// A vector is usable when it has the declared dimension, finite components and norm 1.
pub(crate) fn usable(vector: &[f32], dimension: usize) -> bool {
    vector.len() == dimension && vector.iter().all(|x| x.is_finite()) && {
        let norm: f64 = vector.iter().map(|x| f64::from(*x) * f64::from(*x)).sum();
        (norm - 1.0).abs() <= 0.001
    }
}

fn from_bytes(bytes: &[u8], dimension: usize) -> Option<Vec<f32>> {
    if bytes.len() != dimension * 4 {
        return None;
    }
    let vector: Vec<f32> = bytes
        .chunks_exact(4)
        .map(|p| f32::from_le_bytes(p.try_into().expect("four bytes")))
        .collect();
    usable(&vector, dimension).then_some(vector)
}

fn to_bytes(vector: &[f32]) -> Vec<u8> {
    vector.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn storage_failed() {
    // The authorized passages can still be ranked from their text.
    eprintln!("semantic vector storage unavailable; serving this request from memory");
    tracing::warn!(
        codice = "graph.vettori-non-salvati",
        "archivio dei vettori non disponibile: la richiesta usa la memoria"
    );
}

impl View {
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    /// Ranks the passages against the question: positions and cosines, best first, at most `limit`.
    /// Equal scores keep the order of the passages. With a vault, vectors are read from and
    /// written to its cache, a block at a time, so a timeout keeps the work already done.
    pub(crate) fn rank(
        &mut self,
        encoder: &mut dyn Encode,
        vault: Option<&Vault>,
        query: &str,
        passages: &[&str],
        limit: usize,
        deadline: Instant,
    ) -> Result<Vec<(usize, f64)>> {
        if passages.is_empty() {
            self.clear();
            return Ok(Vec::new());
        }
        let dimension = encoder.dimension();
        if !valid_dimension(dimension) {
            return Err("invalid vector dimension from the encoder".into());
        }
        // Another tool or model: the vectors in memory are not comparable.
        if self.namespace != Some(encoder.namespace()) {
            self.clear();
            self.namespace = Some(encoder.namespace());
        }
        let keys: Vec<[u8; 32]> = passages
            .iter()
            .map(|p| *blake3::hash(p.as_bytes()).as_bytes())
            .collect();
        if keys != self.keys {
            self.update(encoder, vault, keys, passages, deadline)?;
        }
        let question = encoder
            .encode(Kind::Query, &[query], deadline)?
            .pop()
            .filter(|v| usable(v, dimension))
            .ok_or("invalid query vector from the encoder")?;
        let mut scores = Vec::with_capacity(passages.len());
        for (position, &row) in self.occurrences.iter().enumerate() {
            let vector = &self.vectors[row * dimension..][..dimension];
            let score: f32 = vector.iter().zip(&question).map(|(a, b)| a * b).sum();
            if !score.is_finite() {
                return Err("nonfinite cosine".into());
            }
            scores.push((position, f64::from(score.clamp(-1.0, 1.0))));
        }
        scores.sort_by(|a, b| b.1.total_cmp(&a.1));
        scores.truncate(limit);
        Ok(scores)
    }

    fn update(
        &mut self,
        encoder: &mut dyn Encode,
        vault: Option<&Vault>,
        keys: Vec<[u8; 32]>,
        passages: &[&str],
        deadline: Instant,
    ) -> Result<()> {
        let dimension = encoder.dimension();
        let mut first = Vec::new();
        let mut order = HashMap::new();
        for (position, key) in keys.iter().enumerate() {
            if !order.contains_key(key) {
                order.insert(*key, first.len());
                first.push((position, *key));
            }
        }
        let missing: Vec<(usize, [u8; 32])> = first
            .iter()
            .filter(|(_, key)| !self.rows.contains_key(key))
            .copied()
            .collect();
        let restored = restore(encoder, vault, &missing, passages, deadline)?;
        let mut vectors = Vec::with_capacity(first.len() * dimension);
        for (_, key) in &first {
            match self.rows.get(key) {
                Some(&row) => {
                    vectors.extend_from_slice(&self.vectors[row * dimension..][..dimension])
                }
                None => vectors.extend_from_slice(&restored[key]),
            }
        }
        self.occurrences = keys.iter().map(|key| order[key]).collect();
        self.rows = order;
        self.vectors = vectors;
        self.keys = keys;
        Ok(())
    }
}

/// Vectors of the distinct texts not in memory: from the cache when there is a vault, else encoded.
fn restore(
    encoder: &mut dyn Encode,
    vault: Option<&Vault>,
    missing: &[(usize, [u8; 32])],
    passages: &[&str],
    deadline: Instant,
) -> Result<HashMap<[u8; 32], Vec<f32>>> {
    let dimension = encoder.dimension();
    let namespace = encoder.namespace();
    let mut cache: Option<PassageEmbeddingCache> = None;
    if let Some(vault) = vault {
        match vault.passage_embedding_cache() {
            Ok(handle) => cache = Some(handle),
            Err(_) => storage_failed(),
        }
    }
    let mut restored = HashMap::with_capacity(missing.len());
    for block in missing.chunks(MAX_EMBEDDING_BATCH) {
        let keys: Vec<[u8; 32]> = block.iter().map(|(_, key)| *key).collect();
        let stored = match &cache {
            Some(handle) => handle.get(&namespace, &keys).unwrap_or_else(|_| {
                storage_failed();
                vec![None; keys.len()]
            }),
            None => vec![None; keys.len()],
        };
        let mut fresh = Vec::new();
        for (record, &(position, key)) in stored.into_iter().zip(block) {
            match record.and_then(|bytes| from_bytes(&bytes, dimension)) {
                Some(vector) => {
                    restored.insert(key, vector);
                }
                None => fresh.push((position, key)),
            }
        }
        if fresh.is_empty() {
            continue;
        }
        let texts: Vec<&str> = fresh
            .iter()
            .map(|(position, _)| passages[*position])
            .collect();
        let vectors = encoder.encode(Kind::Passage, &texts, deadline)?;
        if vectors.len() != texts.len() || !vectors.iter().all(|v| usable(v, dimension)) {
            return Err("invalid passage vectors from the encoder".into());
        }
        if let Some(handle) = &cache {
            let entries: Vec<([u8; 32], Vec<u8>)> = fresh
                .iter()
                .zip(&vectors)
                .map(|((_, key), vector)| (*key, to_bytes(vector)))
                .collect();
            if handle.put(&namespace, &entries).is_err() {
                storage_failed();
                cache = None;
            }
        }
        for ((_, key), vector) in fresh.into_iter().zip(vectors) {
            restored.insert(key, vector);
        }
    }
    Ok(restored)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// Deterministic unit vectors from the text; counts what it was asked to encode.
    struct Fake {
        namespace: [u8; 32],
        encoded: Vec<String>,
        bad: bool,
    }

    impl Fake {
        fn new(label: &str) -> Self {
            Self {
                namespace: *blake3::hash(label.as_bytes()).as_bytes(),
                encoded: Vec::new(),
                bad: false,
            }
        }
    }

    fn vector(text: &str) -> Vec<f32> {
        // Shared words give closer vectors: a bag of words over 8 buckets.
        let mut v = [0.01f32; 8];
        for word in text.split_whitespace() {
            v[usize::from(blake3::hash(word.as_bytes()).as_bytes()[0]) % 8] += 1.0;
        }
        let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        v.iter().map(|x| x / norm).collect()
    }

    impl Encode for Fake {
        fn dimension(&self) -> usize {
            8
        }
        fn namespace(&self) -> [u8; 32] {
            self.namespace
        }
        fn encode(
            &mut self,
            kind: Kind,
            texts: &[&str],
            deadline: Instant,
        ) -> Result<Vec<Vec<f32>>> {
            if Instant::now() >= deadline {
                return Err("semantic encoder timed out".into());
            }
            if kind == Kind::Passage {
                self.encoded.extend(texts.iter().map(|t| t.to_string()));
            }
            Ok(texts
                .iter()
                .map(|t| if self.bad { vec![1.0; 8] } else { vector(t) })
                .collect())
        }
    }

    fn later() -> Instant {
        Instant::now() + Duration::from_secs(60)
    }

    #[test]
    fn ranks_by_cosine_and_encodes_each_distinct_text_once() {
        let mut view = View::default();
        let mut fake = Fake::new("a");
        let passages = [
            "dry storage archive",
            "meeting on thursday",
            "dry storage archive",
            "storage",
        ];
        let ranked = view
            .rank(&mut fake, None, "dry storage", &passages, 4, later())
            .unwrap();
        assert_eq!(fake.encoded.len(), 3);
        assert!(ranked.windows(2).all(|p| p[0].1 >= p[1].1));
        let score = |i| ranked.iter().find(|(p, _)| *p == i).unwrap().1;
        assert_eq!(score(0), score(2));
        // Equal scores keep the order of the passages.
        let first = ranked.iter().position(|(p, _)| *p == 0).unwrap();
        assert_eq!(ranked[first + 1].0, 2);
        // The same view is not encoded again; a smaller limit is the head of the same ranking.
        assert_eq!(
            view.rank(&mut fake, None, "dry storage", &passages, 2, later())
                .unwrap(),
            ranked[..2]
        );
        assert_eq!(fake.encoded.len(), 3);
        // A view with one new text encodes only that text.
        view.rank(
            &mut fake,
            None,
            "dry storage",
            &["storage", "new text"],
            2,
            later(),
        )
        .unwrap();
        assert_eq!(fake.encoded.len(), 4);
        assert!(
            view.rank(&mut fake, None, "q", &[], 2, later())
                .unwrap()
                .is_empty()
        );
        assert!(view.rows.is_empty());
    }

    #[test]
    fn the_vault_cache_serves_the_same_namespace_and_only_it() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::open(dir.path(), arco_core::PersistMode::Buffer).unwrap();
        let passages = ["dry storage archive", "meeting on thursday"];
        let mut fake = Fake::new("model");
        let ranked = View::default()
            .rank(&mut fake, Some(&vault), "storage", &passages, 2, later())
            .unwrap();
        assert_eq!(fake.encoded.len(), 2);
        // A fresh view (a restart) with the same tool reads the cache instead of encoding.
        let mut again = Fake::new("model");
        assert_eq!(
            View::default()
                .rank(&mut again, Some(&vault), "storage", &passages, 2, later())
                .unwrap(),
            ranked
        );
        assert!(again.encoded.is_empty());
        // Another model does not reuse those vectors.
        let mut other = Fake::new("other model");
        View::default()
            .rank(&mut other, Some(&vault), "storage", &passages, 2, later())
            .unwrap();
        assert_eq!(other.encoded.len(), 2);
        // The cache is derived data: the graph revision does not move.
        assert_eq!(vault.snapshot().unwrap().revision(), 0);
    }

    #[test]
    fn a_new_namespace_drops_the_vectors_in_memory() {
        let mut view = View::default();
        let passages = ["dry storage archive"];
        view.rank(&mut Fake::new("a"), None, "storage", &passages, 1, later())
            .unwrap();
        let mut other = Fake::new("b");
        view.rank(&mut other, None, "storage", &passages, 1, later())
            .unwrap();
        assert_eq!(other.encoded.len(), 1);
    }

    #[test]
    fn vectors_that_are_not_unit_length_and_timeouts_are_errors() {
        let mut fake = Fake::new("a");
        fake.bad = true;
        let error = View::default()
            .rank(&mut fake, None, "q", &["text"], 1, later())
            .unwrap_err();
        assert!(
            error.to_string().contains("invalid passage vectors"),
            "{error}"
        );
        let error = View::default()
            .rank(&mut Fake::new("a"), None, "q", &["text"], 1, Instant::now())
            .unwrap_err();
        assert!(error.to_string().contains("timed out"), "{error}");
        assert!(usable(&vector("a b"), 8));
        assert!(!usable(&[f32::NAN; 8], 8));
        assert!(!usable(&vector("a b")[..7], 8));
    }
}
