use std::collections::BTreeSet;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, mpsc};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::Result;

const WORKER: &str = include_str!("semantic_worker.py");
const TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SemanticConfig {
    python: PathBuf,
    model: PathBuf,
}

impl SemanticConfig {
    pub(crate) fn resolve(&mut self, root: &Path) -> Result<()> {
        if self.python.as_os_str().is_empty() || self.model.as_os_str().is_empty() {
            return Err("semantic configuration requires Python and model paths".into());
        }
        // Canonicalizing a venv's python symlink would bypass its site-packages.
        self.python = root.join(&self.python);
        self.model = root.join(&self.model);
        Ok(())
    }
}

pub(crate) struct SemanticEncoder {
    config: SemanticConfig,
    worker: Mutex<Option<Worker>>,
}

#[derive(Serialize)]
struct Request<'a> {
    query: &'a str,
    passages: &'a [&'a str],
    limit: usize,
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Reply {
    Ranked { ranked: Vec<(usize, f64)> },
    Failed { error: String },
}

fn scores(bytes: &[u8], count: usize, limit: usize) -> Result<Vec<(usize, f64)>> {
    let ranked = match serde_json::from_slice(bytes)? {
        Reply::Ranked { ranked } => ranked,
        Reply::Failed { error } if error == "model" => {
            return Err("cannot load local C1 model; check the configured checkpoint and Python environment".into());
        }
        Reply::Failed { .. } => return Err("local C1 inference failed".into()),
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
        }
    }

    pub(crate) fn rank(
        &self,
        query: &str,
        passages: &[&str],
        limit: usize,
    ) -> Result<Vec<(usize, f64)>> {
        if query.trim().is_empty() {
            return Err("semantic query must contain text".into());
        }
        let limit = limit.min(passages.len());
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
        })?;
        let worker = state.as_ref().expect("worker initialized");
        let result = worker
            .exchange(input, limit, TIMEOUT)
            .and_then(|bytes| scores(&bytes, passages.len(), limit));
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
        if !config.python.is_file() || !config.model.is_dir() {
            return Err(
                "local C1 requires an installed Python executable and model directory".into(),
            );
        }
        let mut child = Command::new(&config.python)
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
                for (bytes, limit) in receive {
                    let response = (|| {
                        input.write_all(&bytes)?;
                        input.write_all(b"\n")?;
                        input.flush()?;
                        let max = limit.saturating_mul(96).saturating_add(1024);
                        let mut line = Vec::new();
                        output
                            .by_ref()
                            .take(max as u64)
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

    fn exchange(&self, input: Vec<u8>, limit: usize, timeout: Duration) -> Result<Vec<u8>> {
        self.requests
            .send((input, limit))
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
            python: "test-interpreter".into(),
            model: ".".into(),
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
        let encoder = SemanticEncoder::new(config);
        assert!(encoder.rank("question", &[], 2).unwrap().is_empty());
        assert!(encoder.rank("  ", &["passage"], 1).is_err());
        assert!(!directory.path().join("starts").exists());
        assert!(encoder.rank("question", &["passage"], 1).is_err());
        for _ in 0..2 {
            assert_eq!(
                encoder.rank("question", &["passage"], 1).unwrap(),
                [(0, 0.5)]
            );
        }
        assert_eq!(
            std::fs::read(directory.path().join("starts")).unwrap(),
            b"xx"
        );
        // The fake worker always returns index zero, even on an empty bank.
        // A failed clear discards it and keeps the empty answer available.
        assert!(encoder.rank("question", &[], 2).unwrap().is_empty());
        assert_eq!(
            encoder.rank("question", &["passage"], 1).unwrap(),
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
        assert_eq!(scores(valid, 3, 3).unwrap(), [(1, 0.7), (0, 0.4), (2, 0.4)]);
        for invalid in [
            r#"{"ranked":[[3,1],[0,0]]}"#,
            r#"{"ranked":[[0,1],[0,0]]}"#,
            r#"{"ranked":[[0,0],[1,1]]}"#,
            r#"{"ranked":[[1,0],[0,0]]}"#,
            r#"{"ranked":[[0,1.3],[1,0]]}"#,
            r#"{"ranked":[[0,1]]}"#,
            r#"{"error":"model"}"#,
        ] {
            assert!(scores(invalid.as_bytes(), 3, 2).is_err(), "{invalid}");
        }
    }
}
