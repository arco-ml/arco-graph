//! E5 inside arco-graphd: tokenizer, transformer, mean pooling and normalization in Rust,
//! with the same prompts, ranking and vector cache as the Python worker.
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use arco_core::{MAX_EMBEDDING_BATCH, MAX_EMBEDDING_BYTES, PassageEmbeddingCache, Vault};
use candle_core::{DType, Device, Tensor};
use candle_nn::VarBuilder;
use candle_transformers::models::{bert, xlm_roberta};
use serde_json::{Value, json};
use tokenizers::{Tokenizer, TruncationParams};

use crate::Result;

const PASSAGE_PROMPT: &str = "passage: ";
const QUERY_PROMPT: &str = "query: ";
/// Bump when tokenization, pooling, precision or normalization changes.
const CACHE_FORMAT: &str = "arco-e5-passage/f32le-native-v1";
/// Keep equal to the exact versions pinned in arco-graphd/Cargo.toml: they are part of the cache identity.
const RUNTIME: [&str; 2] = ["candle 0.9.1", "tokenizers 0.22.2"];
const DEFAULT_MAX_TOKENS: usize = 512;
/// Files that shape the vectors. Weights and tokenizer are required; the others are read when present.
const IDENTITY_FILES: [&str; 8] = [
    "config.json",
    "model.safetensors",
    "tokenizer.json",
    "tokenizer_config.json",
    "special_tokens_map.json",
    "modules.json",
    "sentence_bert_config.json",
    "1_Pooling/config.json",
];

enum Network {
    Bert(bert::BertModel),
    XlmRoberta(xlm_roberta::XLMRobertaModel),
}

pub(super) struct NativeEncoder {
    network: Network,
    tokenizer: Tokenizer,
    dimension: usize,
    namespace: [u8; 32],
    // The view ranked last: one row per distinct passage text, and the row of every position.
    keys: Vec<[u8; 32]>,
    rows: HashMap<[u8; 32], usize>,
    vectors: Vec<f32>,
    occurrences: Vec<usize>,
}

fn read_json(path: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

/// sentence-transformers describes its pipeline in modules.json. Only Transformer → mean Pooling
/// (→ Normalize) gives E5 vectors; anything else is refused rather than ranked differently.
fn check_pipeline(root: &Path) -> Result<()> {
    let modules = root.join("modules.json");
    if !modules.is_file() {
        return Ok(());
    }
    let modules = read_json(&modules)?;
    let kinds: Vec<&str> = modules
        .as_array()
        .ok_or("modules.json is not a list")?
        .iter()
        .map(|module| module["type"].as_str().unwrap_or_default())
        .collect();
    let expected = [
        "sentence_transformers.models.Transformer",
        "sentence_transformers.models.Pooling",
    ];
    if kinds.len() < 2
        || kinds[..2] != expected
        || !(kinds.len() == 2 || kinds[2..] == ["sentence_transformers.models.Normalize"])
    {
        return Err("the model pipeline must be Transformer, mean Pooling and Normalize".into());
    }
    let pooling = modules[1]["path"]
        .as_str()
        .ok_or("pooling module without a path")?;
    let pooling = read_json(&root.join(pooling).join("config.json"))?;
    let mean_only = pooling.as_object().is_some_and(|modes| {
        modes.iter().all(|(name, value)| {
            !name.starts_with("pooling_mode_")
                || (name == "pooling_mode_mean_tokens") == (value == &json!(true))
        })
    });
    if !mean_only || pooling["pooling_mode_mean_tokens"] != json!(true) {
        return Err("the model pooling must be the mean of the tokens".into());
    }
    Ok(())
}

fn cpu_features() -> Vec<&'static str> {
    let mut features = vec![std::env::consts::ARCH, std::env::consts::OS];
    #[cfg(target_arch = "x86_64")]
    {
        for (name, present) in [
            ("avx", std::arch::is_x86_feature_detected!("avx")),
            ("avx2", std::arch::is_x86_feature_detected!("avx2")),
            ("fma", std::arch::is_x86_feature_detected!("fma")),
            ("f16c", std::arch::is_x86_feature_detected!("f16c")),
            ("avx512f", std::arch::is_x86_feature_detected!("avx512f")),
        ] {
            if present {
                features.push(name);
            }
        }
    }
    features
}

impl NativeEncoder {
    pub(super) fn load(root: &Path) -> Result<Self> {
        check_pipeline(root)?;
        for required in ["config.json", "model.safetensors", "tokenizer.json"] {
            if !root.join(required).is_file() {
                return Err(format!("the model directory has no {required}").into());
            }
        }
        // The identity hashes the very bytes that are loaded, so a file replaced meanwhile cannot mix in.
        let mut files: HashMap<&str, Vec<u8>> = HashMap::new();
        let mut digests = Vec::new();
        for name in IDENTITY_FILES {
            let path = root.join(name);
            if path.is_file() {
                let bytes = fs::read(&path)?;
                digests.push((name, blake3::hash(&bytes).to_hex().to_string()));
                files.insert(name, bytes);
            }
        }
        let config: Value = serde_json::from_slice(&files["config.json"])?;
        let device = Device::Cpu;
        let weights = VarBuilder::from_buffered_safetensors(
            files.remove("model.safetensors").expect("weights read"),
            DType::F32,
            &device,
        )?;
        let network = match config["model_type"].as_str() {
            Some("bert") => Network::Bert(bert::BertModel::load(
                weights,
                &serde_json::from_value(config.clone())?,
            )?),
            Some("xlm-roberta") => Network::XlmRoberta(xlm_roberta::XLMRobertaModel::new(
                &serde_json::from_value(config.clone())?,
                weights,
            )?),
            _ => return Err("only bert and xlm-roberta models are supported".into()),
        };
        let dimension = config["hidden_size"]
            .as_u64()
            .and_then(|d| usize::try_from(d).ok())
            .filter(|d| (1..=MAX_EMBEDDING_BYTES / 4).contains(d))
            .ok_or("invalid hidden_size")?;
        let positions = config["max_position_embeddings"].as_u64().unwrap_or(512) as usize;
        // XLM-RoBERTa positions start after the padding index.
        let limit = if config["model_type"] == "xlm-roberta" {
            positions.saturating_sub(2)
        } else {
            positions
        };
        let max_tokens = if let Some(declared) = files.get("sentence_bert_config.json") {
            serde_json::from_slice::<Value>(declared)?["max_seq_length"]
                .as_u64()
                .ok_or("sentence_bert_config.json without max_seq_length")? as usize
        } else {
            DEFAULT_MAX_TOKENS.min(limit)
        };
        if !(1..=limit).contains(&max_tokens) {
            return Err("max_seq_length exceeds the model positions".into());
        }
        let mut tokenizer = Tokenizer::from_bytes(&files["tokenizer.json"])?;
        tokenizer.with_truncation(Some(TruncationParams {
            max_length: max_tokens,
            ..Default::default()
        }))?;
        tokenizer.with_padding(None);

        let mut identity = blake3::Hasher::new();
        identity.update(&serde_json::to_vec(&json!([
            CACHE_FORMAT,
            PASSAGE_PROMPT,
            QUERY_PROMPT,
            "mean",
            "normalize",
            max_tokens,
            dimension,
            RUNTIME,
            cpu_features(),
            digests
        ]))?);
        Ok(Self {
            network,
            tokenizer,
            dimension,
            namespace: *identity.finalize().as_bytes(),
            keys: Vec::new(),
            rows: HashMap::new(),
            vectors: Vec::new(),
            occurrences: Vec::new(),
        })
    }

    pub(super) fn clear(&mut self) {
        self.keys.clear();
        self.rows.clear();
        self.vectors.clear();
        self.occurrences.clear();
    }

    fn encode(&self, text: &str) -> Result<Vec<f32>> {
        let device = Device::Cpu;
        let encoding = self.tokenizer.encode(text, true)?;
        let ids = Tensor::new(encoding.get_ids(), &device)?.unsqueeze(0)?;
        let mask = Tensor::new(encoding.get_attention_mask(), &device)?.unsqueeze(0)?;
        let types = ids.zeros_like()?;
        let hidden = match &self.network {
            Network::Bert(model) => model.forward(&ids, &types, Some(&mask))?,
            Network::XlmRoberta(model) => model.forward(&ids, &mask, &types, None, None, None)?,
        };
        let weights = mask.to_dtype(DType::F32)?.unsqueeze(2)?;
        let mean = hidden
            .broadcast_mul(&weights)?
            .sum(1)?
            .broadcast_div(&weights.sum(1)?)?;
        let norm = mean.sqr()?.sum_keepdim(1)?.sqrt()?;
        let vector: Vec<f32> = mean.broadcast_div(&norm)?.squeeze(0)?.to_vec1()?;
        if vector.len() != self.dimension || !normalized(&vector) {
            return Err("invalid passage embedding".into());
        }
        Ok(vector)
    }

    /// Encodes on every core, one passage per task. Vectors do not depend on the number of threads.
    fn encode_all(&self, texts: &[String], deadline: Instant) -> Result<Vec<Vec<f32>>> {
        let next = AtomicUsize::new(0);
        let stop = AtomicBool::new(false);
        let results = Mutex::new(vec![Vec::new(); texts.len()]);
        let failure = Mutex::new(None);
        let workers = std::thread::available_parallelism()
            .map_or(1, |n| n.get())
            .min(texts.len());
        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| {
                    while !stop.load(Ordering::Relaxed) {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let Some(text) = texts.get(index) else { break };
                        let outcome = if Instant::now() >= deadline {
                            Err("local C1 encoder timed out".into())
                        } else {
                            self.encode(text)
                        };
                        match outcome {
                            Ok(vector) => {
                                results.lock().unwrap_or_else(PoisonError::into_inner)[index] =
                                    vector
                            }
                            Err(error) => {
                                stop.store(true, Ordering::Relaxed);
                                failure
                                    .lock()
                                    .unwrap_or_else(PoisonError::into_inner)
                                    .get_or_insert(error);
                            }
                        }
                    }
                });
            }
        });
        if let Some(error) = failure.into_inner().unwrap_or_else(PoisonError::into_inner) {
            return Err(error);
        }
        Ok(results.into_inner().unwrap_or_else(PoisonError::into_inner))
    }

    /// Vectors of the distinct texts not in the last view: from the vault cache when allowed, else encoded.
    /// Each block is stored as soon as it is encoded, so a timeout keeps the work already done.
    fn restore(
        &self,
        missing: &[(usize, [u8; 32])],
        passages: &[&str],
        vault: Option<&Vault>,
        deadline: Instant,
    ) -> Result<HashMap<[u8; 32], Vec<f32>>> {
        let mut cache: Option<PassageEmbeddingCache> = None;
        let mut unavailable = vault.is_none();
        let mut restored = HashMap::with_capacity(missing.len());
        for block in missing.chunks(MAX_EMBEDDING_BATCH) {
            let keys: Vec<[u8; 32]> = block.iter().map(|(_, key)| *key).collect();
            if cache.is_none() && !unavailable {
                match vault.expect("vault available").passage_embedding_cache() {
                    Ok(handle) => cache = Some(handle),
                    Err(_) => unavailable = storage_failed(),
                }
            }
            let mut rows = match &cache {
                Some(handle) => handle.get(&self.namespace, &keys).unwrap_or_else(|_| {
                    unavailable = storage_failed();
                    vec![None; keys.len()]
                }),
                None => vec![None; keys.len()],
            };
            if unavailable {
                cache = None;
            }
            let mut fresh = Vec::new();
            for (slot, &(position, key)) in rows.iter_mut().zip(block) {
                match slot.take().and_then(|bytes| self.decode(&bytes)) {
                    Some(vector) => {
                        restored.insert(key, vector);
                    }
                    None => fresh.push((position, key)),
                }
            }
            if fresh.is_empty() {
                continue;
            }
            let texts: Vec<String> = fresh
                .iter()
                .map(|(position, _)| format!("{PASSAGE_PROMPT}{}", passages[*position]))
                .collect();
            let vectors = self.encode_all(&texts, deadline)?;
            let entries: Vec<([u8; 32], Vec<u8>)> = fresh
                .iter()
                .zip(&vectors)
                .map(|((_, key), vector)| {
                    (*key, vector.iter().flat_map(|x| x.to_le_bytes()).collect())
                })
                .collect();
            if let Some(handle) = &cache
                && handle.put(&self.namespace, &entries).is_err()
            {
                storage_failed();
                cache = None;
                unavailable = true;
            }
            for ((_, key), vector) in fresh.into_iter().zip(vectors) {
                restored.insert(key, vector);
            }
        }
        Ok(restored)
    }

    fn decode(&self, bytes: &[u8]) -> Option<Vec<f32>> {
        if bytes.len() != self.dimension * 4 {
            return None;
        }
        let vector: Vec<f32> = bytes
            .chunks_exact(4)
            .map(|p| f32::from_le_bytes(p.try_into().expect("four bytes")))
            .collect();
        normalized(&vector).then_some(vector)
    }

    pub(super) fn rank(
        &mut self,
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
        let keys: Vec<[u8; 32]> = passages
            .iter()
            .map(|p| *blake3::hash(p.as_bytes()).as_bytes())
            .collect();
        if keys != self.keys {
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
            let restored = self.restore(&missing, passages, vault, deadline)?;
            let mut vectors = Vec::with_capacity(first.len() * self.dimension);
            for (_, key) in &first {
                match self.rows.get(key) {
                    Some(&row) => vectors
                        .extend_from_slice(&self.vectors[row * self.dimension..][..self.dimension]),
                    None => vectors.extend_from_slice(&restored[key]),
                }
            }
            self.occurrences = keys.iter().map(|key| order[key]).collect();
            self.rows = order;
            self.vectors = vectors;
            self.keys = keys;
        }
        let question = self.encode(&format!("{QUERY_PROMPT}{query}"))?;
        let mut scores = Vec::with_capacity(passages.len());
        for (position, &row) in self.occurrences.iter().enumerate() {
            let vector = &self.vectors[row * self.dimension..][..self.dimension];
            let score: f32 = vector.iter().zip(&question).map(|(a, b)| a * b).sum();
            if !score.is_finite() {
                return Err("nonfinite cosine".into());
            }
            scores.push((position, f64::from(score.clamp(-1.0, 1.0))));
        }
        // Stable: equal scores keep the order of the passages.
        scores.sort_by(|a, b| b.1.total_cmp(&a.1));
        scores.truncate(limit);
        Ok(scores)
    }
}

fn normalized(vector: &[f32]) -> bool {
    let norm: f64 = vector.iter().map(|x| f64::from(*x) * f64::from(*x)).sum();
    (norm - 1.0).abs() <= 0.001
}

fn storage_failed() -> bool {
    // The authorized passages can still be ranked from the original text.
    eprintln!("local C1 vector storage unavailable; serving this request from memory");
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// A tiny random BERT with a word-level tokenizer, written like a Hugging Face directory.
    fn tiny_model(root: &Path) {
        use candle_nn::VarMap;
        use tokenizers::models::wordlevel::WordLevel;
        use tokenizers::pre_tokenizers::whitespace::Whitespace;

        let words = [
            "[UNK]", "[CLS]", "[SEP]", "query:", "passage:", "invoice", "fattura", "archive",
            "dry", "storage", "meeting", "thursday", "payment",
        ];
        let config = json!({
            "model_type":"bert","vocab_size":words.len(),"hidden_size":8,"num_hidden_layers":1,
            "num_attention_heads":2,"intermediate_size":16,"hidden_act":"gelu","hidden_dropout_prob":0.0,
            "attention_probs_dropout_prob":0.0,"max_position_embeddings":32,"type_vocab_size":2,
            "initializer_range":0.02,"layer_norm_eps":1e-12,"pad_token_id":0,
            "position_embedding_type":"absolute","use_cache":false
        });
        fs::write(root.join("config.json"), config.to_string()).unwrap();
        let map = VarMap::new();
        let builder = VarBuilder::from_varmap(&map, DType::F32, &Device::Cpu);
        bert::BertModel::load(builder, &serde_json::from_value(config).unwrap()).unwrap();
        map.save(root.join("model.safetensors")).unwrap();
        let vocab = words
            .iter()
            .enumerate()
            .map(|(i, w)| (w.to_string(), i as u32))
            .collect();
        let model = WordLevel::builder()
            .vocab(vocab)
            .unk_token("[UNK]".into())
            .build()
            .unwrap();
        let mut tokenizer = Tokenizer::new(model);
        tokenizer.with_pre_tokenizer(Some(Whitespace {}));
        tokenizer.save(root.join("tokenizer.json"), false).unwrap();
    }

    fn later() -> Instant {
        Instant::now() + Duration::from_secs(60)
    }

    #[test]
    fn ranks_like_a_cosine_and_repeated_text_shares_its_vector() {
        let dir = tempfile::tempdir().unwrap();
        tiny_model(dir.path());
        let mut encoder = NativeEncoder::load(dir.path()).unwrap();
        let passages = [
            "invoice payment",
            "archive dry storage",
            "meeting thursday",
            "invoice payment",
        ];
        let ranked = encoder
            .rank(None, "fattura", &passages, 4, later())
            .unwrap();
        assert_eq!(ranked.len(), 4);
        assert!(ranked.windows(2).all(|p| p[0].1 >= p[1].1));
        let score = |i| ranked.iter().find(|(p, _)| *p == i).unwrap().1;
        assert_eq!(score(0), score(3));
        // The view is kept: one row per distinct text.
        assert_eq!(encoder.rows.len(), 3);
        assert_eq!(encoder.occurrences, [0, 1, 2, 0]);
        // A smaller limit is the head of the same ranking; an empty view clears the state.
        assert_eq!(
            encoder
                .rank(None, "fattura", &passages, 2, later())
                .unwrap(),
            ranked[..2]
        );
        assert!(
            encoder
                .rank(None, "fattura", &[], 2, later())
                .unwrap()
                .is_empty()
        );
        assert!(encoder.rows.is_empty());
    }

    #[test]
    fn vectors_come_back_from_the_vault_cache_under_the_same_model_identity() {
        let dir = tempfile::tempdir().unwrap();
        let model = dir.path().join("model");
        fs::create_dir(&model).unwrap();
        tiny_model(&model);
        let vault = Vault::open(dir.path().join("vault"), arco_core::PersistMode::Buffer).unwrap();
        let passages = ["invoice payment", "archive dry storage"];
        let mut first = NativeEncoder::load(&model).unwrap();
        let ranked = first
            .rank(Some(&vault), "fattura", &passages, 2, later())
            .unwrap();
        let cache = vault.passage_embedding_cache().unwrap();
        let keys: Vec<[u8; 32]> = passages
            .iter()
            .map(|p| *blake3::hash(p.as_bytes()).as_bytes())
            .collect();
        assert!(
            cache
                .get(&first.namespace, &keys)
                .unwrap()
                .iter()
                .all(Option::is_some)
        );

        // A reload has the same identity and reads the stored rows instead of encoding:
        // a planted unit vector shows up in the scores.
        let mut second = NativeEncoder::load(&model).unwrap();
        assert_eq!(second.namespace, first.namespace);
        assert_eq!(
            second
                .rank(Some(&vault), "fattura", &passages, 2, later())
                .unwrap(),
            ranked
        );
        let question = second.encode("query: fattura").unwrap();
        let planted: Vec<u8> = question.iter().flat_map(|x| x.to_le_bytes()).collect();
        cache.put(&second.namespace, &[(keys[1], planted)]).unwrap();
        let mut third = NativeEncoder::load(&model).unwrap();
        let ranked = third
            .rank(Some(&vault), "fattura", &passages, 2, later())
            .unwrap();
        assert_eq!(ranked[0].0, 1);
        assert!((ranked[0].1 - 1.0).abs() < 1e-5);

        // Other weights are another model: nothing is reused.
        tiny_model(&model);
        let other = NativeEncoder::load(&model).unwrap();
        assert_ne!(other.namespace, first.namespace);
        assert_eq!(vault.snapshot().unwrap().revision(), 0);
    }

    #[test]
    fn a_past_deadline_stops_encoding_with_a_timeout() {
        let dir = tempfile::tempdir().unwrap();
        tiny_model(dir.path());
        let mut encoder = NativeEncoder::load(dir.path()).unwrap();
        let error = encoder
            .rank(None, "fattura", &["invoice payment"], 1, Instant::now())
            .unwrap_err();
        assert!(error.to_string().contains("timed out"), "{error}");
    }

    #[test]
    fn only_bert_or_xlm_roberta_with_mean_pooling_is_loaded() {
        let dir = tempfile::tempdir().unwrap();
        tiny_model(dir.path());
        let modules = json!([
            {"idx":0,"name":"0","path":"","type":"sentence_transformers.models.Transformer"},
            {"idx":1,"name":"1","path":"1_Pooling","type":"sentence_transformers.models.Pooling"},
            {"idx":2,"name":"2","path":"2_Normalize","type":"sentence_transformers.models.Normalize"}
        ]);
        fs::write(dir.path().join("modules.json"), modules.to_string()).unwrap();
        fs::create_dir(dir.path().join("1_Pooling")).unwrap();
        let pooling = |cls: bool, mean: bool| {
            fs::write(
                dir.path().join("1_Pooling/config.json"),
                json!({"word_embedding_dimension":8,"pooling_mode_cls_token":cls,
                       "pooling_mode_mean_tokens":mean,"pooling_mode_max_tokens":false})
                .to_string(),
            )
            .unwrap();
        };
        pooling(false, true);
        assert!(NativeEncoder::load(dir.path()).is_ok());
        pooling(true, false);
        let error = NativeEncoder::load(dir.path()).err().unwrap();
        assert!(error.to_string().contains("mean"), "{error}");
        pooling(false, true);
        let mut dense = modules.clone();
        dense[2]["type"] = json!("sentence_transformers.models.Dense");
        fs::write(dir.path().join("modules.json"), dense.to_string()).unwrap();
        assert!(NativeEncoder::load(dir.path()).is_err());
        fs::remove_file(dir.path().join("modules.json")).unwrap();
        let mut config: Value = read_json(&dir.path().join("config.json")).unwrap();
        config["model_type"] = json!("gpt2");
        fs::write(dir.path().join("config.json"), config.to_string()).unwrap();
        let error = NativeEncoder::load(dir.path()).err().unwrap();
        assert!(error.to_string().contains("bert"), "{error}");
        fs::remove_file(dir.path().join("tokenizer.json")).unwrap();
        assert!(
            NativeEncoder::load(dir.path())
                .err()
                .unwrap()
                .to_string()
                .contains("tokenizer.json")
        );
    }
}
