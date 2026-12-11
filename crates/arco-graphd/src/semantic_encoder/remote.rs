//! The `encode` capability of a connected tool, seen as an [`Encode`]r.
use std::time::Instant;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::json;

use super::view::{Encode, Kind, valid_dimension};
use crate::Result;
use crate::connector::{ConnectorConfig, Tool};

/// Texts per request: the deadline is checked between two blocks.
pub(crate) const BLOCK: usize = 64;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Capability {
    dimension: usize,
    namespace: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Vectors {
    vectors: Vec<String>,
}

pub(crate) struct RemoteEncoder {
    tool: Tool,
    dimension: usize,
    namespace: [u8; 32],
}

impl RemoteEncoder {
    pub(crate) fn start(config: &ConnectorConfig, deadline: Instant) -> Result<Self> {
        let tool = Tool::start(config, deadline)?;
        if !tool.hello.capabilities.iter().any(|c| c == "encode") {
            return Err(format!(
                "connector tool {} has no encode capability",
                tool.hello.tool
            )
            .into());
        }
        let capability: Capability = tool
            .hello
            .encode
            .clone()
            .and_then(|value| serde_json::from_value(value).ok())
            .ok_or("connector tool without a valid encode description")?;
        if !valid_dimension(capability.dimension) {
            return Err("connector tool declares an invalid vector dimension".into());
        }
        let namespace = blake3::Hash::from_hex(&capability.namespace)
            .map_err(|_| "connector tool namespace must be 64 hexadecimal digits")?;
        eprintln!(
            "connector tool {} {} ready, {} dimensions",
            tool.hello.tool, tool.hello.version, capability.dimension
        );
        tracing::info!(
            codice = "graph.connettore-pronto",
            strumento = %tool.hello.tool,
            versione_strumento = %tool.hello.version,
            dimensioni = capability.dimension,
            "connettore pronto"
        );
        Ok(Self {
            tool,
            dimension: capability.dimension,
            namespace: *namespace.as_bytes(),
        })
    }
}

impl Encode for RemoteEncoder {
    fn dimension(&self) -> usize {
        self.dimension
    }

    fn namespace(&self) -> [u8; 32] {
        self.namespace
    }

    fn encode(&mut self, kind: Kind, texts: &[&str], deadline: Instant) -> Result<Vec<Vec<f32>>> {
        let width = (self.dimension * 4).div_ceil(3) * 4;
        let mut vectors = Vec::with_capacity(texts.len());
        for block in texts.chunks(BLOCK) {
            let request = json!({"encode":{"kind":kind.name(),"texts":block}});
            let max_reply = 4096 + block.len() * (width + 4);
            let reply = self.tool.request(&request, max_reply, deadline)?;
            // The tool's words are not passed to clients: they could quote the texts.
            if reply.get("error").is_some() {
                return Err("semantic encoder failed".into());
            }
            let encoded = serde_json::from_value::<Vectors>(reply)
                .map_err(|_| "connector tool answered encode with an unexpected frame")?
                .vectors;
            if encoded.len() != block.len() {
                return Err("connector tool returned a different number of vectors".into());
            }
            for value in encoded {
                let bytes = STANDARD
                    .decode(value)
                    .map_err(|_| "connector tool returned a vector that is not base64")?;
                if bytes.len() != self.dimension * 4 {
                    return Err("connector tool returned a vector of the wrong dimension".into());
                }
                vectors.push(
                    bytes
                        .chunks_exact(4)
                        .map(|p| f32::from_le_bytes(p.try_into().expect("four bytes")))
                        .collect(),
                );
            }
        }
        Ok(vectors)
    }
}
