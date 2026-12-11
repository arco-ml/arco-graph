//! Semantic retrieval of one vault: the connected tool that encodes texts, and the view that
//! keeps, caches and ranks their vectors (see docs/connettore.md).
use std::sync::Mutex;
use std::time::{Duration, Instant};

use arco_core::Vault;
use serde::Deserialize;
use serde_json::Value;

use crate::Result;
use crate::connector::ConnectorConfig;

mod remote;
mod view;

use remote::RemoteEncoder;
use view::View;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SemanticConfig {
    /// Name of an entry of `connectors` whose tool offers `encode`.
    connector: Option<String>,
    #[serde(default = "cache_enabled")]
    persistent_cache: bool,
    /// Time allowed for one ranking call, encoding included (1–86400 s, default 120).
    #[serde(default = "default_timeout")]
    timeout_secs: u64,
    // Keys of the Python worker removed in v0.9.0: accepted only to explain the change.
    python: Option<Value>,
    model: Option<Value>,
}

fn default_timeout() -> u64 {
    120
}

fn cache_enabled() -> bool {
    true
}

impl SemanticConfig {
    /// Checks the entry and returns the name of its connector.
    pub(crate) fn validate(&self) -> Result<&str> {
        if self.python.is_some() || self.model.is_some() {
            return Err("semantic.python and semantic.model are no longer supported: declare the encoder in connectors and name it in semantic.connector".into());
        }
        crate::limits::check("semantic.timeout_secs", self.timeout_secs, 1, 86_400)?;
        Ok(self
            .connector
            .as_deref()
            .filter(|name| !name.is_empty())
            .ok_or("semantic requires a connector name")?)
    }
}

pub(crate) struct SemanticEncoder {
    config: SemanticConfig,
    connector: ConnectorConfig,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    encoder: Option<RemoteEncoder>,
    view: View,
}

impl SemanticEncoder {
    pub(crate) fn new(config: SemanticConfig, connector: ConnectorConfig) -> Self {
        Self {
            config,
            connector,
            state: Mutex::new(State::default()),
        }
    }

    /// Positions of the passages with their cosine, best first. One call at a time per vault;
    /// the tool starts at the first call with passages and is stopped after any failure.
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
        let deadline = Instant::now() + Duration::from_secs(self.config.timeout_secs);
        let mut state = self
            .state
            .lock()
            .map_err(|_| "semantic encoder unavailable")?;
        let State { encoder, view } = &mut *state;
        if passages.is_empty() || limit == 0 {
            view.clear();
            return Ok(Vec::new());
        }
        if encoder.is_none() {
            match RemoteEncoder::start(&self.connector, deadline) {
                Ok(started) => *encoder = Some(started),
                Err(error) => {
                    eprintln!("semantic encoder connector: {error}");
                    tracing::error!(
                        codice = "graph.connettore-avvio",
                        eccezione.tipo = "connector",
                        eccezione.messaggio = %error,
                        eccezione.stack = %crate::log::error_chain(&*error),
                        "il connettore del codificatore semantico non parte"
                    );
                    return Err(if error.to_string().contains("timed out") {
                        "semantic encoder timed out".into()
                    } else {
                        "cannot start the semantic encoder connector; check its configuration"
                            .into()
                    });
                }
            }
        }
        let tool = encoder.as_mut().expect("encoder started");
        let cache = self.config.persistent_cache.then_some(vault);
        match view.rank(tool, cache, query, passages, limit, deadline) {
            Ok(ranked) => Ok(ranked),
            Err(error) => {
                // A failed or late tool is stopped; the next call starts it again and
                // finds in the cache every block already encoded.
                *encoder = None;
                view.clear();
                let message = error.to_string();
                eprintln!("semantic ranking: {message}");
                tracing::error!(
                    codice = "graph.connettore-ordine",
                    eccezione.tipo = "connector",
                    eccezione.messaggio = %message,
                    eccezione.stack = %crate::log::error_chain(&*error),
                    "il codificatore semantico non ha ordinato i passaggi"
                );
                Err(if message.contains("timed out") {
                    "semantic encoder timed out".into()
                } else {
                    "semantic encoder failed".into()
                })
            }
        }
    }
}
