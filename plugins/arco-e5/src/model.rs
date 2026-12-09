//! The E5 model: loading a Hugging Face directory (BERT or XLM-RoBERTa), the identity of
//! everything that determines the vectors, and mean-pooled, normalized vectors on every core.
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use candle_core::{DType, Device, Tensor};
use candle_nn::VarBuilder;
use candle_transformers::models::{bert, xlm_roberta};
use serde_json::{Value, json};
use tokenizers::{Tokenizer, TruncationParams};

use crate::Result;

pub const PASSAGE_PROMPT: &str = "passage: ";
pub const QUERY_PROMPT: &str = "query: ";
/// Bump when tokenization, pooling, precision or normalization changes.
const CACHE_FORMAT: &str = "arco-e5-passage/f32le-native-v1";
/// Keep equal to the exact versions pinned in Cargo.toml: they are part of the cache identity.
const RUNTIME: [&str; 2] = ["candle 0.9.1", "tokenizers 0.22.2"];
const DEFAULT_MAX_TOKENS: usize = 512;
/// The largest vector arco-graphd accepts (4 bytes per component, 16 KiB).
const MAX_DIMENSION: usize = 4096;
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
pub struct Model {
    network: Network,
    tokenizer: Tokenizer,
    pub dimension: usize,
    /// Identity of the model bytes, tokenizer, prompts, length, libraries and CPU features.
    pub namespace: [u8; 32],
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
impl Model {
    pub fn load(root: &Path) -> Result<Self> {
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
            .filter(|d| (1..=MAX_DIMENSION).contains(d))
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
        })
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

    /// Encodes every text on every core, one text per task. The vectors do not depend on the
    /// number of threads. The prompt is added here: it belongs to the model.
    pub fn encode_all(&self, prompt: &str, texts: &[String]) -> Result<Vec<Vec<f32>>> {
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
                        match self.encode(&format!("{prompt}{text}")) {
                            Ok(vector) => {
                                results.lock().unwrap_or_else(PoisonError::into_inner)[index] =
                                    vector;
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
}

fn normalized(vector: &[f32]) -> bool {
    let norm: f64 = vector.iter().map(|x| f64::from(*x) * f64::from(*x)).sum();
    (norm - 1.0).abs() <= 0.001
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A tiny random BERT with a word-level tokenizer, written like a Hugging Face directory.
    pub(crate) fn tiny_model(root: &Path) {
        use candle_nn::VarMap;
        use tokenizers::models::wordlevel::WordLevel;
        use tokenizers::pre_tokenizers::whitespace::Whitespace;

        let words = [
            "[UNK]", "[CLS]", "[SEP]", "query", "passage", ":", "invoice", "fattura", "archive",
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

    fn texts(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn vectors_are_unit_length_and_repeatable_and_the_prompt_matters() {
        let dir = tempfile::tempdir().unwrap();
        tiny_model(dir.path());
        let model = Model::load(dir.path()).unwrap();
        let input = texts(&["invoice payment", "archive dry storage", "invoice payment"]);
        let vectors = model.encode_all(PASSAGE_PROMPT, &input).unwrap();
        assert_eq!(vectors.len(), 3);
        assert!(
            vectors
                .iter()
                .all(|v| v.len() == model.dimension && normalized(v))
        );
        assert_eq!(vectors[0], vectors[2]);
        assert_ne!(vectors[0], vectors[1]);
        assert_eq!(model.encode_all(PASSAGE_PROMPT, &input).unwrap(), vectors);
        let query = model.encode_all(QUERY_PROMPT, &input[..1]).unwrap();
        assert_ne!(query[0], vectors[0]);
        assert!(model.encode_all(PASSAGE_PROMPT, &[]).unwrap().is_empty());
    }

    #[test]
    fn the_namespace_follows_the_model_bytes() {
        let dir = tempfile::tempdir().unwrap();
        tiny_model(dir.path());
        let first = Model::load(dir.path()).unwrap();
        assert_eq!(Model::load(dir.path()).unwrap().namespace, first.namespace);
        // New random weights are another model.
        tiny_model(dir.path());
        assert_ne!(Model::load(dir.path()).unwrap().namespace, first.namespace);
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
        assert!(Model::load(dir.path()).is_ok());
        pooling(true, false);
        let error = Model::load(dir.path()).err().unwrap();
        assert!(error.to_string().contains("mean"), "{error}");
        pooling(false, true);
        let mut dense = modules.clone();
        dense[2]["type"] = json!("sentence_transformers.models.Dense");
        fs::write(dir.path().join("modules.json"), dense.to_string()).unwrap();
        assert!(Model::load(dir.path()).is_err());
        fs::remove_file(dir.path().join("modules.json")).unwrap();
        let mut config: Value = read_json(&dir.path().join("config.json")).unwrap();
        config["model_type"] = json!("gpt2");
        fs::write(dir.path().join("config.json"), config.to_string()).unwrap();
        let error = Model::load(dir.path()).err().unwrap();
        assert!(error.to_string().contains("bert"), "{error}");
        fs::remove_file(dir.path().join("tokenizer.json")).unwrap();
        assert!(
            Model::load(dir.path())
                .err()
                .unwrap()
                .to_string()
                .contains("tokenizer.json")
        );
    }
}
