use std::collections::BTreeSet;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use arco_core::Vault;
use serde::{Deserialize, Serialize};

use crate::Result;

mod cache;
mod native;
use cache::CacheExchange;
use native::NativeEncoder;

const WORKER: &str = include_str!("semantic_worker.py");

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SemanticConfig {
    /// Optional since v0.9.0: without it arco-graphd encodes in its own process, without Python.
    #[serde(default)]
    python: Option<PathBuf>,
    model: PathBuf,
    #[serde(default = "cache_enabled")]
    persistent_cache: bool,
    /// Time allowed for one ranking call, encoding included (1–86400 s, default 120).
    #[serde(default = "default_timeout")]
    timeout_secs: u64,
}

fn default_timeout() -> u64 {
    120
}

fn cache_enabled() -> bool {
    true
}

impl SemanticConfig {
    pub(crate) fn resolve(&mut self, root: &Path) -> Result<()> {
        if self.model.as_os_str().is_empty()
            || self
                .python
                .as_ref()
                .is_some_and(|p| p.as_os_str().is_empty())
        {
            return Err("semantic configuration requires a model path (and a nonempty python path when given)".into());
        }
        crate::limits::check("semantic.timeout_secs", self.timeout_secs, 1, 86_400)?;
        // Canonicalizing a venv's python symlink would bypass its site-packages.
        self.python = self.python.as_ref().map(|python| root.join(python));
        self.model = root.join(&self.model);
        Ok(())
    }
}

pub(crate) struct SemanticEncoder {
    config: SemanticConfig,
    worker: Mutex<Option<Worker>>,
    native: Mutex<Option<NativeEncoder>>,
}

#[derive(Serialize)]
struct Request<'a> {
    query: &'a str,
    passages: &'a [&'a str],
    limit: usize,
    persistent_cache: bool,
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Reply {
    Ranked {
        ranked: Vec<(usize, f64)>,
    },
    Failed {
        error: String,
    },
    Lookup {
        lookup: Vec<usize>,
        namespace: String,
        dimension: usize,
    },
    Store {
        store: Vec<(usize, String)>,
    },
}

fn scores(reply: Reply, count: usize, limit: usize) -> Result<Vec<(usize, f64)>> {
    let ranked = match reply {
        Reply::Ranked { ranked } => ranked,
        Reply::Failed { error } if error == "model" => {
            return Err("cannot load local C1 model; check the configured checkpoint and Python environment".into());
        }
        Reply::Failed { .. } => return Err("local C1 inference failed".into()),
        _ => return Err("unexpected local C1 cache frame".into()),
    };
    let mut seen = BTreeSet::new();
    if ranked.len() != limit
        || ranked
            .iter()
            .any(|&(i, score)| i >= count || !(-1.0..=1.0).contains(&score) || !seen.insert(i))
        || ranked.windows(2).any(|p| {
            let [(a, x), (b, y)] = [p[0], p[1]];
            x < y || (x == y && a > b)
        })
    {
        return Err("invalid ranking from local C1 encoder".into());
    }
    Ok(ranked)
}

impl SemanticEncoder {
    pub(crate) fn new(config: SemanticConfig) -> Self {
        Self {
            config,
            worker: Mutex::new(None),
            native: Mutex::new(None),
        }
    }

    /// Same contract as the Python worker: one request at a time per vault, the model loaded
    /// at the first ranking with passages, and the vectors of the last view kept in memory.
    fn rank_native(
        &self,
        vault: &Vault,
        query: &str,
        passages: &[&str],
        limit: usize,
    ) -> Result<Vec<(usize, f64)>> {
        let deadline = Instant::now() + Duration::from_secs(self.config.timeout_secs);
        let mut state = self
            .native
            .lock()
            .map_err(|_| "local C1 encoder unavailable")?;
        if state.is_none() {
            if limit == 0 {
                return Ok(Vec::new());
            }
            match NativeEncoder::load(&self.config.model) {
                Ok(encoder) => *state = Some(encoder),
                Err(error) => {
                    eprintln!("local C1 model: {error}");
                    return Err(
                        "cannot load local C1 model; check the configured checkpoint".into(),
                    );
                }
            }
        }
        let encoder = state.as_mut().expect("encoder loaded");
        let result = encoder.rank(
            self.config.persistent_cache.then_some(vault),
            query,
            passages,
            limit,
            deadline,
        );
        match result {
            Ok(ranked) => Ok(ranked),
            Err(error) => {
                // The model stays loaded; the view is rebuilt from the cache at the next call.
                encoder.clear();
                if passages.is_empty() {
                    return Ok(Vec::new());
                }
                let message = error.to_string();
                Err(if message.contains("timed out") {
                    "local C1 encoder timed out".into()
                } else {
                    "local C1 inference failed".into()
                })
            }
        }
    }

    pub(crate) fn rank(
        &self,
        vault: &Vault,
        query: &str,
        passages: &[&str],
        limit: usize,
    ) -> Result<Vec<(usize, f64)>> {
        if query.trim().is_empty() {
            return Err("semantic query must contain text".into());
        }
        let limit = limit.min(passages.len());
        if self.config.python.is_none() {
            return self.rank_native(vault, query, passages, limit);
        }
        // One in-flight request per vault so that replies cannot cross reader contexts.
        let mut state = self
            .worker
            .lock()
            .map_err(|_| "local C1 encoder unavailable")?;
        if state.is_none() {
            if limit == 0 {
                return Ok(Vec::new());
            }
            *state = Some(Worker::start(&self.config)?);
        }
        let input = serde_json::to_vec(&Request {
            query,
            passages,
            limit,
            persistent_cache: self.config.persistent_cache,
        })?;
        let worker = state.as_ref().expect("worker initialized");
        let result = worker.rank(
            input,
            passages,
            limit,
            self.config.persistent_cache.then_some(vault),
            Duration::from_secs(self.config.timeout_secs),
        );
        if result.is_err() {
            *state = None;
            // Dropping a failed worker also clears its cache. A known-empty
            // view can still be answered without a working encoder.
            if passages.is_empty() {
                return Ok(Vec::new());
            }
        }
        result
    }
}

struct Worker {
    child: Child,
    requests: mpsc::Sender<(Vec<u8>, usize)>,
    replies: mpsc::Receiver<io::Result<Vec<u8>>>,
}

impl Worker {
    fn start(config: &SemanticConfig) -> Result<Self> {
        let python = config
            .python
            .as_ref()
            .ok_or("no Python worker configured")?;
        if !python.is_file() || !config.model.is_dir() {
            return Err(
                "local C1 requires an installed Python executable and model directory".into(),
            );
        }
        let mut child = Command::new(python)
            .args(["-I", "-u", "-c", WORKER])
            .arg(&config.model)
            .env("HF_HUB_OFFLINE", "1")
            .env("TRANSFORMERS_OFFLINE", "1")
            .env("HF_HUB_DISABLE_TELEMETRY", "1")
            .env("TOKENIZERS_PARALLELISM", "false")
            .env("OMP_NUM_THREADS", "4")
            .env("OPENBLAS_NUM_THREADS", "1")
            .env("VECLIB_MAXIMUM_THREADS", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("cannot start local C1 encoder: {e}"))?;
        let mut input = child.stdin.take().expect("piped stdin");
        let mut output = BufReader::new(child.stdout.take().expect("piped stdout"));
        let (requests, receive) = mpsc::channel::<(Vec<u8>, usize)>();
        let (send, replies) = mpsc::channel();
        let worker = Self {
            child,
            requests,
            replies,
        };
        // Both pipes can block, including stdin during model startup. Keep both
        // off the caller's thread so its deadline also covers writing the frame.
        thread::Builder::new()
            .name("arco-c1-io".into())
            .spawn(move || {
                for (bytes, max_reply) in receive {
                    let response = (|| {
                        input.write_all(&bytes)?;
                        input.write_all(b"\n")?;
                        input.flush()?;
                        let mut line = Vec::new();
                        output
                            .by_ref()
                            .take(max_reply as u64)
                            .read_until(b'\n', &mut line)?;
                        if line.last() != Some(&b'\n') {
                            return Err(io::Error::new(
                                io::ErrorKind::InvalidData,
                                "incomplete C1 encoder response",
                            ));
                        }
                        Ok(line)
                    })();
                    let failed = response.is_err();
                    if send.send(response).is_err() || failed {
                        break;
                    }
                }
            })?;
        Ok(worker)
    }

    fn rank(
        &self,
        mut input: Vec<u8>,
        passages: &[&str],
        limit: usize,
        vault: Option<&Vault>,
        timeout: Duration,
    ) -> Result<Vec<(usize, f64)>> {
        let deadline = Instant::now() + timeout;
        // A lookup contains up to 64 positions. A store can be larger only
        // after we have authorized the corresponding positions and vector width.
        let control_limit = 4096 + limit * 96;
        let mut max_reply = control_limit;
        let mut cache = vault.map(|v| CacheExchange::new(v, passages));
        loop {
            let timeout = deadline
                .checked_duration_since(Instant::now())
                .ok_or("local C1 encoder timed out")?;
            let bytes = self.exchange(input, max_reply, timeout)?;
            match serde_json::from_slice(&bytes)? {
                Reply::Lookup {
                    lookup,
                    namespace,
                    dimension,
                } => {
                    let state = cache.as_mut().ok_or("unexpected local C1 cache lookup")?;
                    (input, max_reply) =
                        state.lookup(&namespace, dimension, &lookup, control_limit)?;
                }
                Reply::Store { store } => {
                    let state = cache.as_mut().ok_or("unexpected local C1 cache store")?;
                    state.store(store)?;
                    input = br#"{"stored":true}"#.to_vec();
                    max_reply = control_limit;
                }
                reply => return scores(reply, passages.len(), limit),
            }
        }
    }

    fn exchange(&self, input: Vec<u8>, max_reply: usize, timeout: Duration) -> Result<Vec<u8>> {
        self.requests
            .send((input, max_reply))
            .map_err(|_| "local C1 encoder stopped")?;
        match self.replies.recv_timeout(timeout) {
            Ok(reply) => Ok(reply?),
            Err(mpsc::RecvTimeoutError::Timeout) => Err("local C1 encoder timed out".into()),
            Err(mpsc::RecvTimeoutError::Disconnected) => Err("local C1 encoder stopped".into()),
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    fn synthetic_worker(directory: &Path, script: &str) -> SemanticConfig {
        use std::{fs, os::unix::fs::PermissionsExt};

        let executable = directory.join("test-interpreter");
        fs::write(&executable, format!("#!/bin/sh\n{script}")).unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
        let mut config = SemanticConfig {
            python: Some("test-interpreter".into()),
            model: ".".into(),
            persistent_cache: true,
            timeout_secs: 120,
        };
        config.resolve(directory).unwrap();
        config
    }

    #[cfg(unix)]
    #[test]
    fn stalled_worker_does_not_block_the_caller_on_either_pipe() {
        let directory = tempfile::tempdir().unwrap();
        let config = synthetic_worker(directory.path(), "IFS= read -r line; IFS= read -r another");
        let worker = Worker::start(&config).unwrap();
        let error = worker
            .exchange(b"{}".to_vec(), 1, Duration::from_millis(100))
            .unwrap_err();
        assert!(error.to_string().contains("timed out"));
    }

    #[cfg(unix)]
    #[test]
    fn broken_worker_is_replaced_and_healthy_worker_is_reused() {
        let directory = tempfile::tempdir().unwrap();
        let config = synthetic_worker(
            directory.path(),
            r#"printf x >> "$5/starts"
if [ ! -f "$5/ready" ]; then
    : > "$5/ready"
    IFS= read -r request
    printf 'invalid-response\n'
    exit 1
fi
while IFS= read -r request; do
    printf '{"ranked":[[0,0.5]]}\n'
done
"#,
        );
        let vault = Vault::open(
            directory.path().join("vault"),
            arco_core::PersistMode::Buffer,
        )
        .unwrap();
        let encoder = SemanticEncoder::new(config);
        assert!(encoder.rank(&vault, "question", &[], 2).unwrap().is_empty());
        assert!(encoder.rank(&vault, "  ", &["passage"], 1).is_err());
        assert!(!directory.path().join("starts").exists());
        assert!(encoder.rank(&vault, "question", &["passage"], 1).is_err());
        for _ in 0..2 {
            assert_eq!(
                encoder.rank(&vault, "question", &["passage"], 1).unwrap(),
                [(0, 0.5)]
            );
        }
        assert_eq!(
            std::fs::read(directory.path().join("starts")).unwrap(),
            b"xx"
        );
        // The fake worker always returns index zero, even on an empty bank.
        // A failed clear discards it and keeps the empty answer available.
        assert!(encoder.rank(&vault, "question", &[], 2).unwrap().is_empty());
        assert_eq!(
            encoder.rank(&vault, "question", &["passage"], 1).unwrap(),
            [(0, 0.5)]
        );
        assert_eq!(
            std::fs::read(directory.path().join("starts")).unwrap(),
            b"xxx"
        );
    }

    #[test]
    fn ranking_requires_unique_authorized_indices_and_stable_finite_scores() {
        let valid = br#"{"ranked":[[1,0.7],[0,0.4],[2,0.4]]}"#;
        assert_eq!(
            scores(serde_json::from_slice(valid).unwrap(), 3, 3).unwrap(),
            [(1, 0.7), (0, 0.4), (2, 0.4)]
        );
        for invalid in [
            r#"{"ranked":[[3,1],[0,0]]}"#,
            r#"{"ranked":[[0,1],[0,0]]}"#,
            r#"{"ranked":[[0,0],[1,1]]}"#,
            r#"{"ranked":[[1,0],[0,0]]}"#,
            r#"{"ranked":[[0,1.3],[1,0]]}"#,
            r#"{"ranked":[[0,1]]}"#,
            r#"{"error":"model"}"#,
        ] {
            assert!(
                scores(serde_json::from_str(invalid).unwrap(), 3, 2).is_err(),
                "{invalid}"
            );
        }
    }
}
