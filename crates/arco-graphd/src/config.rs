//! The service configuration: reading the file, checking every value and resolving the
//! relative paths against the file's directory. Nothing here opens a vault or a socket.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

use arco_core::PersistMode;
use arco_core::codec::Codec;
use arco_doc::{DocumentLinkProfile, ExtractionProfile};
use arco_proto::{AccessRing, ReadContext};
use serde::Deserialize;

use crate::Result;
use crate::connector::ConnectorConfig;
use crate::federation::Federation;
use crate::limits::Limits;
use crate::semantic_encoder::SemanticConfig;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Durability {
    Buffer,
    SyncData,
    SyncAll,
}

impl From<Durability> for PersistMode {
    fn from(durability: Durability) -> Self {
        match durability {
            Durability::Buffer => Self::Buffer,
            Durability::SyncData => Self::SyncData,
            Durability::SyncAll => Self::SyncAll,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct VaultConfig {
    pub(crate) path: PathBuf,
    pub(crate) durability: Durability,
    pub(crate) forward_cache_bytes: Option<usize>,
    /// MiB of the storage block cache of this vault (G10), from 1 to 65536; 64 by default.
    pub(crate) cache_mb: Option<u64>,
    #[serde(default)]
    pub(crate) extraction_profile: ExtractionProfile,
    #[serde(default)]
    pub(crate) document_reference_profile: DocumentLinkProfile,
    pub(crate) semantic: Option<SemanticConfig>,
    #[serde(default)]
    pub(crate) create: bool,
    pub(crate) originals_compression: Option<OriginalsCompression>,
    pub(crate) native_text_max_bytes: Option<usize>,
    /// Read the set of active document versions in full at every new revision, instead of
    /// updating the one of an earlier revision. Off by default; for comparing the two.
    #[serde(default)]
    pub(crate) full_active_set_recompute: bool,
    /// The main branch holds documents of every scope up to this ring (one vault per
    /// project, one scope per agent). Off by default: the main branch keeps its own policy.
    pub(crate) main_branch_ring: Option<AccessRing>,
    /// Fields of the documents indexed by value for `corpus_select` (from v0.8.0).
    #[serde(default)]
    pub(crate) field_indexes: Vec<String>,
    /// `true` keeps the whole history of this vault: `corpus_purge` and `branch_control` prune
    /// are refused, even to management (G4, for audited vaults such as the plan's). Off by
    /// default, as before.
    #[serde(default)]
    pub(crate) keep_history: bool,
    /// `true` makes this vault the shared zone of a project (`<progetto>.condivisa`, K2): every
    /// write and every branch stay at Public or Operational. Off by default, as before.
    #[serde(default)]
    pub(crate) shared_zone: bool,
    /// K6: secrets that stop an export of this vault, by hash: never in clear text here.
    #[serde(default)]
    declared_secrets: Vec<SecretHash>,
    #[serde(skip)]
    pub(crate) codec: Option<Codec>,
    #[serde(skip)]
    pub(crate) pack_threads: usize,
    /// The connector named by `semantic.connector`, resolved at load.
    #[serde(skip)]
    pub(crate) semantic_connector: Option<ConnectorConfig>,
}

/// Codec used to repack originals after ingestion, for example `{"codec":"brotli","level":11}`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct OriginalsCompression {
    pub(crate) codec: String,
    pub(crate) level: Option<u8>,
    /// Threads that compress one group of originals together (1–64, default 1).
    pub(crate) threads: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Permission {
    #[serde(default)]
    pub context: ReadContext,
    /// See every scope registered in the vault, including those registered after startup.
    #[serde(default)]
    pub all_scopes: bool,
    #[serde(default)]
    pub write: bool,
    #[serde(default)]
    pub manage: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Session {
    pub(crate) token_hash: Option<String>,
    #[serde(default)]
    pub(crate) peer_token_files: BTreeMap<String, PathBuf>,
    pub(crate) vaults: BTreeMap<String, Permission>,
}

impl Session {
    pub fn permission(&self, vault: &str) -> Result<&Permission> {
        Ok(self.vaults.get(vault).ok_or("vault not authorized")?)
    }
}

const MAX_REQUEST_CEILING: u64 = 1024 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SecretHash {
    blake3: String,
    bytes: usize,
}

impl VaultConfig {
    pub(crate) fn declared_secrets(&self) -> Result<Vec<arco_doc::DeclaredSecret>> {
        self.declared_secrets
            .iter()
            .map(|secret| {
                let blake3 = blake3::Hash::from_hex(&secret.blake3)
                    .map_err(|_| "declared_secrets: blake3 must be 64 hex characters")?;
                if secret.bytes == 0 {
                    return Err("declared_secrets: bytes must be above zero".into());
                }
                Ok(arco_doc::DeclaredSecret {
                    blake3,
                    bytes: secret.bytes,
                })
            })
            .collect()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Config {
    /// Largest JSON-RPC request accepted on stdio and local HTTP, in bytes.
    pub(crate) max_request_bytes: Option<u64>,
    pub(crate) vaults: BTreeMap<String, VaultConfig>,
    pub(crate) sessions: BTreeMap<String, Session>,
    pub(crate) federation: Option<Federation>,
    pub(crate) https: Option<crate::transport::https::Listener>,
    #[serde(default)]
    pub(crate) limits: Limits,
    /// External tools, by name (protocol in docs/connettore.md).
    #[serde(default)]
    pub(crate) connectors: BTreeMap<String, ConnectorConfig>,
}

/// Session names with the hash of their token, for HTTP and HTTPS authentication.
pub(crate) type Tokens = Vec<(String, blake3::Hash)>;

impl Config {
    /// Reads and checks the configuration at `path`.
    pub(crate) fn load(path: &Path) -> Result<(Self, Tokens)> {
        let mut config: Self = serde_json::from_slice(&fs::read(path)?)?;
        let root = path
            .canonicalize()?
            .parent()
            .ok_or("configuration has no parent")?
            .to_path_buf();
        if config
            .max_request_bytes
            .is_some_and(|limit| !(1024..=MAX_REQUEST_CEILING).contains(&limit))
        {
            return Err("max_request_bytes must be between 1 KiB and 1 GiB".into());
        }
        config.limits.validate()?;
        for connector in config.connectors.values_mut() {
            connector.resolve(&root)?;
        }
        let mut paths = BTreeSet::new();
        let mut identities = BTreeMap::<std::path::PathBuf, (&str, String)>::new();
        for (name, vault) in config.vaults.iter_mut() {
            vault.extraction_profile.validate()?;
            if let Some(mb) = vault.cache_mb {
                crate::limits::check("cache_mb", mb, 1, 65_536)?;
            }
            if let Some(packing) = &vault.originals_compression {
                vault.codec = Some(Codec::parse(&packing.codec, packing.level)?);
                let threads = packing.threads.unwrap_or(1);
                crate::limits::check("originals_compression.threads", threads, 1, 64)?;
                vault.pack_threads = threads;
            }
            if let Some(semantic) = &vault.semantic {
                let name = semantic.validate()?;
                let connector = config.connectors.get(name).ok_or_else(|| {
                    format!("semantic.connector names an unknown connector: {name}")
                })?;
                vault.semantic_connector = Some(connector.clone());
            }
            let candidate = root.join(&vault.path);
            // R-015: on a volume that ignores case (NTFS, default APFS) or Unicode form (APFS),
            // `Dati` and `dati` are one folder. The check uses the name as written, under its
            // canonical parent, so it refuses at the first start and at every one after, alike
            // on every system.
            // A path without a filename (such as `.`) keeps only the canonical check below.
            if let (Some(file), Some(parent)) = (candidate.file_name(), candidate.parent()) {
                let written = file.to_string_lossy().into_owned();
                let folded: String = unicode_normalization::UnicodeNormalization::nfc(
                    written.to_lowercase().as_str(),
                )
                .collect();
                let identity = parent.canonicalize()?.join(folded);
                if let Some((other, other_written)) = identities.get(&identity) {
                    if *other_written != written {
                        return Err(format!(
                            "configuration names the same vault twice, up to case or Unicode \
                             form: {other} ({other_written}), {name} ({written})"
                        )
                        .into());
                    }
                    return Err("configuration aliases the same vault more than once".into());
                }
                identities.insert(identity, (name.as_str(), written));
            }
            vault.path = if candidate.exists() {
                candidate.canonicalize()?
            } else {
                let parent = candidate
                    .parent()
                    .ok_or("vault has no parent")?
                    .canonicalize()?;
                parent.join(candidate.file_name().ok_or("vault has no filename")?)
            };
            if !paths.insert(vault.path.clone()) {
                return Err("configuration aliases the same vault more than once".into());
            }
        }
        if let Some(federation) = &mut config.federation {
            federation.validate(&root, |vault| config.vaults.contains_key(vault))?;
        }
        if let Some(listener) = &mut config.https {
            listener.resolve(&root)?;
        }
        let mut tokens = Vec::new();
        for (name, session) in &mut config.sessions {
            for (vault, permission) in &mut session.vaults {
                if !config.vaults.contains_key(vault) {
                    return Err("session references an unknown vault".into());
                }
                permission.context.allowed_scopes.sort_unstable();
                permission.context.allowed_scopes.dedup();
            }
            for (authority, path) in &mut session.peer_token_files {
                if !config
                    .federation
                    .as_ref()
                    .is_some_and(|federation| federation.has_peer(authority))
                {
                    return Err("session references an unknown federation peer".into());
                }
                *path = root.join(&*path);
            }
            if let Some(raw) = &session.token_hash {
                let hash = blake3::Hash::from_hex(raw)?;
                if tokens.iter().any(|(_, existing)| *existing == hash) {
                    return Err("duplicate session token".into());
                }
                tokens.push((name.clone(), hash));
            }
        }
        Ok((config, tokens))
    }
}
