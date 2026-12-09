use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use arco_core::codec::Codec;

use arco_core::{
    Claim, Condition, CorpusInput, DocumentFields, Entity, EntityRef, FieldValue, PersistMode,
    Segment, SourceLocation, Vault, VaultOptions, Windowed,
};
use arco_doc::{
    DocumentLinkProfile, ExtractionProfile, Format, SearchIndex, markdown_document_links,
};
use arco_proto::{
    AccessRing, BranchId, BranchPolicy, Direction, GraphBatch, Pattern, ReadContext, RevSeq,
    ScopeId, Uid,
};
use base64::Engine;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::connector::ConnectorConfig;
use crate::federation::{Federation, Neighbors, NodeRef};
use crate::limits::{Limits, page};
use crate::owner;
use crate::packer::Packer;
use crate::semantic_encoder::{SemanticConfig, SemanticEncoder};

pub type Result<T> = arco_doc::Result<T>;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Durability {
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
struct VaultConfig {
    path: PathBuf,
    durability: Durability,
    forward_cache_bytes: Option<usize>,
    #[serde(default)]
    extraction_profile: ExtractionProfile,
    #[serde(default)]
    document_reference_profile: DocumentLinkProfile,
    semantic: Option<SemanticConfig>,
    #[serde(default)]
    create: bool,
    originals_compression: Option<OriginalsCompression>,
    native_text_max_bytes: Option<usize>,
    /// The main branch holds documents of every scope up to this ring (one vault per
    /// project, one scope per agent). Off by default: the main branch keeps its own policy.
    main_branch_ring: Option<AccessRing>,
    /// Fields of the documents indexed by value for `corpus_select` (from v0.8.0).
    #[serde(default)]
    field_indexes: Vec<String>,
    #[serde(skip)]
    codec: Option<Codec>,
    #[serde(skip)]
    pack_threads: usize,
    /// The connector named by `semantic.connector`, resolved at load.
    #[serde(skip)]
    semantic_connector: Option<ConnectorConfig>,
}

/// Codec used to repack originals after ingestion, for example `{"codec":"brotli","level":11}`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OriginalsCompression {
    codec: String,
    level: Option<u8>,
    /// Threads that compress one group of originals together (1–64, default 1).
    threads: Option<usize>,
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
    token_hash: Option<String>,
    #[serde(default)]
    peer_token_files: BTreeMap<String, PathBuf>,
    vaults: BTreeMap<String, Permission>,
}

impl Session {
    pub fn permission(&self, vault: &str) -> Result<&Permission> {
        Ok(self.vaults.get(vault).ok_or("vault not authorized")?)
    }
}

const MAX_REQUEST_CEILING: u64 = 1024 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    /// Largest JSON-RPC request accepted on stdio and local HTTP, in bytes.
    max_request_bytes: Option<u64>,
    vaults: BTreeMap<String, VaultConfig>,
    sessions: BTreeMap<String, Session>,
    federation: Option<Federation>,
    https: Option<crate::https::Listener>,
    #[serde(default)]
    limits: Limits,
    /// External tools, by name (protocol in docs/connettore.md).
    #[serde(default)]
    connectors: BTreeMap<String, ConnectorConfig>,
}

struct SearchEntry {
    branch: BranchId,
    revision: RevSeq,
    context: ReadContext,
    index: Arc<SearchIndex>,
}

pub struct Mounted {
    pub vault: Vault,
    search: Mutex<VecDeque<SearchEntry>>,
    search_indexes: usize,
    semantic: Option<SemanticEncoder>,
    packer: Option<Packer>,
}

impl Mounted {
    fn index(
        &self,
        view: &arco_core::GraphSnapshot<'_>,
        context: &ReadContext,
    ) -> Result<Arc<SearchIndex>> {
        let matches = |entry: &SearchEntry| {
            (entry.branch, entry.revision) == (view.branch_id(), view.revision())
                && entry.context.max_ring == context.max_ring
                && entry.context.allowed_scopes == context.allowed_scopes
        };
        if let Some(index) = self
            .search
            .lock()
            .map_err(|_| "search cache unavailable")?
            .iter()
            .find(|entry| matches(entry))
            .map(|entry| Arc::clone(&entry.index))
        {
            return Ok(index);
        }
        let index = Arc::new(SearchIndex::load(view)?);
        let mut cache = self.search.lock().map_err(|_| "search cache unavailable")?;
        while cache.len() >= self.search_indexes {
            cache.pop_front();
        }
        cache.push_back(SearchEntry {
            branch: view.branch_id(),
            revision: view.revision(),
            context: context.clone(),
            index: Arc::clone(&index),
        });
        Ok(index)
    }
}

pub struct Service {
    config: Config,
    tokens: Vec<(String, blake3::Hash)>,
    mounted: Mutex<BTreeMap<String, Arc<Mounted>>>,
    /// Set by long-running transports: mounted vaults then pack originals in the background.
    background: AtomicBool,
    catalog: std::sync::OnceLock<Value>,
}

impl Service {
    pub fn load(path: &Path) -> Result<Self> {
        let mut config: Config = serde_json::from_slice(&fs::read(path)?)?;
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
        for vault in config.vaults.values_mut() {
            vault.extraction_profile.validate()?;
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
        Ok(Self {
            config,
            tokens,
            mounted: Mutex::new(BTreeMap::new()),
            background: AtomicBool::new(false),
            catalog: std::sync::OnceLock::new(),
        })
    }

    /// Pack originals in the background for vaults mounted from now on.
    pub fn enable_background(&self) {
        self.background.store(true, Ordering::SeqCst);
    }

    pub(crate) fn https_listener(&self) -> Result<&crate::https::Listener> {
        Ok(self
            .config
            .https
            .as_ref()
            .ok_or("HTTPS listener is not configured")?)
    }

    pub fn session(&self, name: &str) -> Result<&Session> {
        Ok(self
            .config
            .sessions
            .get(name)
            .ok_or("unknown local session")?)
    }

    pub fn extraction_profile(&self, vault: &str) -> Result<ExtractionProfile> {
        Ok(self
            .config
            .vaults
            .get(vault)
            .ok_or("unknown vault")?
            .extraction_profile)
    }

    /// The MCP tool list, built once with this configuration's limits.
    pub(crate) fn tool_catalog(&self) -> &Value {
        self.catalog
            .get_or_init(|| crate::transport::tool_catalog(&self.config.limits))
    }

    pub fn max_request_bytes(&self) -> u64 {
        self.config
            .max_request_bytes
            .unwrap_or(crate::transport::MAX_INPUT)
    }

    /// Checks one document of `corpus_import` or `corpus_transaction` against the session and
    /// prepares its explicit Markdown links.
    fn document_write(
        &self,
        vault: &str,
        context: &ReadContext,
        operation: Operation,
    ) -> Result<arco_core::DocumentWrite> {
        let mut operation = operation;
        let fields = operation.document.take_fields()?;
        let document = operation.document.into_input()?;
        if document.ring > context.max_ring
            || (document.scope != 0 && !context.allowed_scopes.contains(&document.scope))
        {
            return Err("document classification is outside this context".into());
        }
        let links = if operation.document_format == Some(Format::Markdown) {
            Some(markdown_document_links(
                &document.key,
                std::str::from_utf8(&document.original)?,
                self.document_reference_profile(vault)?,
            ))
        } else {
            None
        };
        Ok(arco_core::DocumentWrite {
            input: document,
            expected: operation.expected.map(Into::into),
            refs: operation.entity_refs,
            links,
            sequence: operation.sequence,
            fields,
        })
    }

    pub fn document_reference_profile(&self, vault: &str) -> Result<DocumentLinkProfile> {
        Ok(self
            .config
            .vaults
            .get(vault)
            .ok_or("unknown vault")?
            .document_reference_profile)
    }

    pub fn authenticate(&self, token: &str) -> Option<&Session> {
        if token.len() < 32 || token.len() > 1024 {
            return None;
        }
        let hash = blake3::hash(token.as_bytes());
        self.tokens
            .iter()
            .find(|(_, allowed)| *allowed == hash)
            .and_then(|(name, _)| self.config.sessions.get(name))
    }

    pub fn vault(&self, session: &Session, name: &str) -> Result<Arc<Mounted>> {
        let permission = session.permission(name)?;
        let config = self.config.vaults.get(name).ok_or("unknown vault")?;
        let mut mounted = self
            .mounted
            .lock()
            .map_err(|_| "vault manager unavailable")?;
        if let Some(vault) = mounted.get(name) {
            return Ok(Arc::clone(vault));
        }
        if !config.path.join("version").is_file() {
            if !config.create || !permission.manage {
                return Err("vault has not been created".into());
            }
            if config.path.exists() {
                return Err("vault creation requires an unused path".into());
            }
        }
        let durability = match config.durability {
            Durability::Buffer => PersistMode::Buffer,
            Durability::SyncData => PersistMode::SyncData,
            Durability::SyncAll => PersistMode::SyncAll,
        };
        let mut options = VaultOptions::default();
        if let Some(budget) = config.forward_cache_bytes {
            options.forward_cache_bytes = budget;
        }
        options.native_text_max_bytes = config.native_text_max_bytes;
        options.main_branch_ring = config.main_branch_ring;
        let opened = match Vault::open_with_options(&config.path, durability, options) {
            Err(error) if error.is_locked() => {
                return Err(owner::locked_message(&config.path).into());
            }
            opened => opened?,
        };
        // Builds the index of a field declared since the last mount; no write when unchanged.
        opened.index_fields(&config.field_indexes)?;
        owner::record(&config.path, self.background.load(Ordering::SeqCst));
        let vault = Arc::new(Mounted {
            vault: opened,
            search: Mutex::new(VecDeque::new()),
            search_indexes: self.config.limits.search_indexes,
            semantic: config
                .semantic
                .clone()
                .zip(config.semantic_connector.clone())
                .map(|(semantic, connector)| SemanticEncoder::new(semantic, connector)),
            packer: config
                .codec
                .map(|codec| Packer::new(codec, config.pack_threads)),
        });
        if let Some(packer) = &vault.packer
            && self.background.load(Ordering::SeqCst)
        {
            packer.start(Arc::downgrade(&vault));
        }
        mounted.insert(name.into(), Arc::clone(&vault));
        Ok(vault)
    }

    fn unmount(&self, session: &Session, name: &str) -> Result<bool> {
        must_manage(session.permission(name)?)?;
        let mut mounted = self
            .mounted
            .lock()
            .map_err(|_| "vault manager unavailable")?;
        let packer = mounted.get(name).and_then(|vault| vault.packer.as_ref());
        if let Some(packer) = packer {
            packer.stop();
        }
        if let Some(vault) = mounted
            .get(name)
            .filter(|vault| Arc::strong_count(vault) > 1)
        {
            if let Some(packer) = &vault.packer
                && self.background.load(Ordering::SeqCst)
            {
                packer.start(Arc::downgrade(vault));
            }
            return Err("vault is in use".into());
        }
        if let Some(vault) = mounted.get(name) {
            vault.vault.flush()?;
        }
        Ok(mounted.remove(name).is_some())
    }

    pub fn execute(&self, session: &Session, method: &str, mut parameters: Value) -> Result<Value> {
        let name = parameters
            .get("vault")
            .and_then(Value::as_str)
            .ok_or("missing vault")?
            .to_owned();
        let permission = session.permission(&name)?;
        // A call may narrow the session's rings and scopes, never widen them.
        let call_context = parameters
            .as_object_mut()
            .and_then(|fields| fields.remove("context"));
        if call_context.is_some()
            && matches!(
                method,
                "vault_unmount"
                    | "vault_mount"
                    | "vault_status"
                    | "vault_pack_originals"
                    | "corpus_purge"
                    | "graph_federation_probe"
            )
        {
            return Err("this tool does not take a call context".into());
        }
        match method {
            "vault_unmount" => {
                serde_json::from_value::<VaultParams>(parameters)?;
                return Ok(json!({"unmounted":self.unmount(session,&name)?}));
            }
            "vault_mount" => {
                serde_json::from_value::<VaultParams>(parameters)?;
                must_manage(permission)?;
                self.vault(session, &name)?;
                return Ok(json!({"mounted":true}));
            }
            "graph_federation_probe" => {
                let node: NodeRef = serde_json::from_value(parameters)?;
                if permission.write
                    || permission.manage
                    || self
                        .config
                        .federation
                        .as_ref()
                        .is_none_or(|federation| federation.authority() != node.authority())
                {
                    return Ok(Value::Null);
                }
                let mounted = self.vault(session, &name)?;
                return match mounted.vault.snapshot_for(
                    node.branch(),
                    Some(node.revision()),
                    &permission.context,
                ) {
                    Ok(view) => node.probe(&view),
                    Err(
                        arco_core::Error::Invalid(_) | arco_core::Error::RevisionCompacted { .. },
                    ) => Ok(Value::Null),
                    Err(error) => Err(error.into()),
                };
            }
            "vault_status" => {
                serde_json::from_value::<VaultParams>(parameters)?;
                let mounts = self
                    .mounted
                    .lock()
                    .map_err(|_| "vault manager unavailable")?;
                let mounted = mounts.get(&name);
                let disk_bytes = if permission.manage {
                    mounted
                        .map(|mounted| mounted.vault.disk_space())
                        .transpose()?
                } else {
                    None
                };
                // The configured codec always; progress only while this process has it mounted.
                let progress = mounted
                    .and_then(|mounted| mounted.packer.as_ref())
                    .map(Packer::snapshot);
                let originals = self.config.vaults.get(&name).and_then(|vault| vault.codec).map(
                    |codec| json!({"codec":codec.name(),"level":codec.level(),"progress":progress}),
                );
                return Ok(
                    json!({"mounted":mounted.is_some(),"disk_bytes":disk_bytes,"originals":originals}),
                );
            }
            "vault_pack_originals" => {
                let p: PackOriginals = serde_json::from_value(parameters)?;
                must_manage(permission)?;
                let mounted = self.vault(session, &name)?;
                let packer = mounted
                    .packer
                    .as_ref()
                    .ok_or("originals_compression is not configured for this vault")?;
                let report = mounted.vault.pack_originals_on(
                    packer.codec,
                    p.max.unwrap_or(u64::MAX),
                    64 * 1024 * 1024,
                    packer.threads,
                )?;
                if let Ok(mut progress) = packer.progress.lock() {
                    progress.add(&report);
                }
                return Ok(json!({
                    "codec": packer.codec.name(), "level": packer.codec.level(),
                    "packed": report.packed, "stored": report.stored,
                    "raw_bytes": report.raw_bytes, "packed_bytes": report.packed_bytes,
                    "done": report.done, "compacted": report.compacted, "millis": report.millis,
                }));
            }
            "corpus_purge" => {
                // Removes the key from every branch and revision, whatever the session sees.
                let p: PurgeDocument = serde_json::from_value(parameters)?;
                must_manage(permission)?;
                let mounted = self.vault(session, &name)?;
                let report = mounted.vault.purge_document(&p.key)?;
                if let Ok(mut cache) = mounted.search.lock() {
                    cache.clear();
                }
                return Ok(serde_json::to_value(report)?);
            }
            _ => {}
        }
        let mounted = self.vault(session, &name)?;
        let vault = &mounted.vault;
        let narrowed;
        let permission = if permission.all_scopes || call_context.is_some() {
            narrowed = Permission {
                context: call_scope(vault, permission, call_context)?,
                all_scopes: false,
                write: permission.write,
                manage: permission.manage,
            };
            &narrowed
        } else {
            permission
        };
        let context = &permission.context;
        match method {
            "graph_put_batch" => {
                must_write(permission)?;
                let p: BatchParams = serde_json::from_value(parameters)?;
                vault.snapshot_for(p.view.branch, p.view.revision, context)?;
                if p.view.revision.is_some() {
                    return Err("mutations target the current branch".into());
                }
                Ok(serde_json::to_value(
                    vault.graph_put_batch_on(p.view.branch, p.batch)?,
                )?)
            }
            "graph_traverse" => {
                let p: Traverse = serde_json::from_value(parameters)?;
                if p.hops > self.config.limits.traverse_hops {
                    return Err("hop limit exceeded".into());
                }
                let view = p.view.open(vault, context)?;
                let uids: Vec<_> = view
                    .traverse(p.uid, &p.predicate, p.hops, p.direction)?
                    .into_iter()
                    .collect();
                Ok(json!({"revision":view.revision(),"uids":uids}))
            }
            "graph_federated_neighbors" => {
                let federation = self
                    .config
                    .federation
                    .as_ref()
                    .ok_or("federation is not configured")?;
                let query: Neighbors = serde_json::from_value(parameters)?;
                let view = vault.snapshot_for(query.branch, query.revision, context)?;
                federation.neighbors(query, &view, context, &session.peer_token_files)
            }
            "get_raw_blob" => {
                let p: Node = serde_json::from_value(parameters)?;
                let view = p.view.open(vault, context)?;
                Ok(json!({"revision":view.revision(),"bytes":view.original(p.uid)?}))
            }
            "graph_pattern_intersect" => {
                let p: Intersect = serde_json::from_value(parameters)?;
                let view = p.view.open(vault, context)?;
                Ok(
                    json!({"revision":view.revision(),"uids":view.pattern_intersect(&p.pattern)?.into_iter().collect::<Vec<_>>()}),
                )
            }
            "graph_update_node" => {
                must_write(permission)?;
                let p: UpdateNode = serde_json::from_value(parameters)?;
                if p.view.revision.is_some() {
                    return Err("mutations target the current branch".into());
                }
                Ok(
                    json!({"revision":vault.update_node_cognition(p.view.branch,p.uid,p.status,p.horizon,context)?}),
                )
            }
            "graph_get_node" => {
                let p: Node = serde_json::from_value(parameters)?;
                let view = p.view.open(vault, context)?;
                let node = view.node(p.uid)?.map(|n| json!({"kind":n.kind,"status":n.status,"horizon":n.horizon,"access_ring":n.access_ring,"scope_id":n.scope_id}));
                Ok(json!({"node":node}))
            }
            "graph_get_edge" => {
                let p: Edge = serde_json::from_value(parameters)?;
                let view = p.view.open(vault, context)?;
                let mut result =
                    json!({"edge":view.edge_properties(p.source,&p.predicate,p.target)?});
                let sources = view.corpus_edge_sources(p.source, &p.predicate, p.target)?;
                if !sources.is_empty() {
                    result["sources"] = serde_json::to_value(sources)?;
                }
                Ok(result)
            }
            "graph_index_motif" => {
                must_write(permission)?;
                let p: MotifPath = serde_json::from_value(parameters)?;
                if p.view.revision.is_some() {
                    return Err("mutations target the current branch".into());
                }
                let names = p.predicates.iter().map(String::as_str).collect::<Vec<_>>();
                let hash = vault.index_motif_for(p.view.branch, &p.vertices, &names, context)?;
                Ok(json!({"hash":hash}))
            }
            "graph_orthogonal_guard" => {
                let p: Node = serde_json::from_value(parameters)?;
                Ok(serde_json::to_value(vault.orthogonal_guard_for(
                    p.view.branch,
                    p.view.revision,
                    p.uid,
                    context,
                )?)?)
            }
            "scope_register" => {
                must_manage(permission)?;
                let p: Scope = serde_json::from_value(parameters)?;
                Ok(json!({"scope":vault.register_scope(&p.name)?}))
            }
            "branch_control" => {
                branch_control(vault, permission, serde_json::from_value(parameters)?)
            }
            "corpus_import" => {
                must_write(permission)?;
                let p: Document = serde_json::from_value(parameters)?;
                p.view.open(vault, context)?;
                if p.view.revision.is_some() {
                    return Err("mutations target the current branch".into());
                }
                let write = self.document_write(
                    &name,
                    context,
                    Operation {
                        document: p.document,
                        document_format: p.document_format,
                        entity_refs: p.entity_refs,
                        expected: p.expected,
                        sequence: None,
                    },
                )?;
                let item = vault
                    .transact(p.view.branch, vec![write])?
                    .pop()
                    .ok_or("missing committed corpus document")?;
                let (doc, written) = (item.document, item.written);
                Ok(
                    json!({"document":doc.uid,"revision":doc.revision,"written":written,"claims":doc.claims.len()}),
                )
            }
            "corpus_transaction" => {
                must_write(permission)?;
                let p: Transaction = serde_json::from_value(parameters)?;
                p.view.open(vault, context)?;
                if p.view.revision.is_some() {
                    return Err("mutations target the current branch".into());
                }
                let max = self.config.limits.transaction_operations;
                if p.operations.is_empty() || p.operations.len() > max {
                    return Err(format!("operations must be between 1 and {max}").into());
                }
                let writes = p
                    .operations
                    .into_iter()
                    .map(|operation| self.document_write(&name, context, operation))
                    .collect::<Result<Vec<_>>>()?;
                let documents = vault.transact(p.view.branch, writes)?;
                let written = documents.iter().any(|item| item.written);
                let revision = documents
                    .iter()
                    .map(|item| item.document.revision)
                    .max()
                    .unwrap_or_default();
                let documents: Vec<_> = documents
                    .into_iter()
                    .map(|item| {
                        let doc = item.document;
                        let mut reply = json!({"key":doc.key,"document":doc.uid,"revision":doc.revision,
                               "written":item.written,"claims":doc.claims.len()});
                        if let Some((sequence, number)) = item.number {
                            reply["sequence"] = json!(sequence);
                            reply["number"] = json!(number);
                        }
                        reply
                    })
                    .collect();
                Ok(json!({"revision":revision,"written":written,"documents":documents}))
            }
            "corpus_sequence" => {
                let p: SequenceQuery = serde_json::from_value(parameters)?;
                let view = p.view.open(vault, context)?;
                let max = self.config.limits.relations;
                if p.limit == 0 || p.limit > max {
                    return Err(format!("sequence limit must be between 1 and {max}").into());
                }
                let page = view.corpus_sequence(&p.sequence, p.after, p.limit)?;
                let documents: Vec<_> = page
                    .documents
                    .into_iter()
                    .map(|(number, doc)| {
                        json!({"number":number,"key":doc.key,"document":doc.uid,"title":doc.title,
                               "version_revision":doc.revision})
                    })
                    .collect();
                let mut reply =
                    json!({"sequence":p.sequence,"revision":view.revision(),"documents":documents});
                if let Some(next) = page.next_after {
                    reply["next_after"] = json!(next);
                }
                Ok(reply)
            }
            "corpus_document" => {
                let p: DocumentByKey = serde_json::from_value(parameters)?;
                let view = p.view.open(vault, context)?;
                Ok(match view.corpus_document(&p.key)? {
                    Some(doc) => {
                        let mut reply = json!({"key":doc.key,"document":doc.uid,"title":doc.title,
                            "version_revision":doc.revision,"revision":view.revision(),
                            "ring":doc.ring,"scope":doc.scope,"claims":doc.claims.len()});
                        if let Some(fields) = view.document_fields(doc.uid)? {
                            reply["subject"] = json!(fields.subject);
                            reply["fields"] = json!(fields.fields);
                        }
                        reply
                    }
                    None => json!({"key":p.key,"document":null,"revision":view.revision()}),
                })
            }
            "corpus_select" => {
                let p: SelectQuery = serde_json::from_value(parameters)?;
                let view = p.view.open(vault, context)?;
                let max = self.config.limits.relations;
                if p.limit == 0 || p.limit > max {
                    return Err(format!("select limit must be between 1 and {max}").into());
                }
                let page = view.corpus_select(&arco_core::Select {
                    kind: p.kind.clone(),
                    condition: p.condition,
                    fields: p.fields,
                    after: p.after,
                    limit: p.limit,
                })?;
                let mut reply =
                    json!({"kind":p.kind,"revision":view.revision(),"entities":page.rows});
                if let Some(next) = page.next_after {
                    reply["next_after"] = json!(next);
                }
                if !page.unindexed.is_empty() {
                    reply["unindexed"] = json!(page.unindexed);
                }
                Ok(reply)
            }
            "corpus_field_values" => {
                let p: FieldValuesQuery = serde_json::from_value(parameters)?;
                let view = p.view.open(vault, context)?;
                let max = self.config.limits.relations;
                if p.limit == 0 || p.limit > max {
                    return Err(format!("field values limit must be between 1 and {max}").into());
                }
                let (values, indexed) =
                    view.corpus_field_values(&p.field, p.kind.as_deref(), p.limit)?;
                Ok(
                    json!({"field":p.field,"revision":view.revision(),"indexed":indexed,"values":values}),
                )
            }
            "corpus_document_links" => {
                let p: DocumentLinks = serde_json::from_value(parameters)?;
                let view = p.view.open(vault, context)?;
                let limit = p.limit.min(self.config.limits.relations);
                let fetched = view.document_links(
                    p.source_key.as_deref(),
                    p.target_key.as_deref(),
                    fetch(p.offset, limit)?,
                )?;
                let (relations, next) = page(fetched, p.offset, limit);
                let mut links = Vec::new();
                for relation in relations {
                    for citation in &relation.sources {
                        let SourceLocation::Lines { first, .. } = citation.location else {
                            return Err("document reference has no physical line".into());
                        };
                        links.push(json!({"source_key":relation.subject.name,"target_key":relation.object.name,
                            "line":first,"source_branch":citation.branch,"source_revision":citation.revision,
                            "source_uid":citation.document,"target_uid":relation.object_uid}));
                    }
                }
                let mut result = json!({"revision":view.revision(),"links":links});
                next_offset(&mut result, "next_offset", next);
                Ok(result)
            }
            "corpus_relations" => {
                let p: Relations = serde_json::from_value(parameters)?;
                let view = p.view.open(vault, context)?;
                // One row more than requested tells whether the answer was cut.
                let limit = p.limit.min(self.config.limits.relations);
                let fetched = view.corpus_relations(p.subject, fetch(p.offset, limit)?)?;
                let (rows, next) = page(fetched, p.offset, limit);
                let mut result =
                    json!({"revision":view.revision(),"relations":rows,"truncated":next.is_some()});
                next_offset(&mut result, "next_offset", next);
                Ok(result)
            }
            "corpus_entity_relations" => {
                let p: EntityRelationsQuery = serde_json::from_value(parameters)?;
                let view = p.view.open(vault, context)?;
                let max = self.config.limits.relations;
                if !(1..=max).contains(&p.limit) {
                    return Err(format!("relation limit must be between 1 and {max}").into());
                }
                let found = view.corpus_entity_relations_page(
                    &p.entity,
                    p.predicate.as_deref(),
                    p.direction,
                    p.offset,
                    p.limit,
                )?;
                let mut result = json!({
                    "revision": view.revision(), "entities": found.entities,
                    "relations": found.relations, "truncated": found.truncated
                });
                let next = found.truncated.then(|| p.offset + p.limit);
                next_offset(&mut result, "next_offset", next);
                Ok(result)
            }
            "corpus_paths" => {
                let p: Paths = serde_json::from_value(parameters)?;
                let view = p.view.open(vault, context)?;
                let limits = &self.config.limits;
                if !(1..=limits.paths).contains(&p.limit) {
                    return Err(format!("path limit must be between 1 and {}", limits.paths).into());
                }
                let found = view.corpus_paths_page(
                    &p.topic,
                    &p.steps,
                    p.offset,
                    p.limit,
                    limits.path_edge_budget,
                )?;
                let mut result = json!({"revision":view.revision(),"paths":found.paths,"truncated":found.truncated});
                if found.budget_exhausted {
                    result["budget_exhausted"] = json!(true);
                }
                let next = (found.truncated && !found.budget_exhausted).then(|| p.offset + p.limit);
                next_offset(&mut result, "next_offset", next);
                Ok(result)
            }
            "corpus_topic_context" => {
                let p: TopicContext = serde_json::from_value(parameters)?;
                let view = p.view.open(vault, context)?;
                let topic = Entity {
                    kind: "argomento".into(),
                    name: p.topic,
                };
                let limits = &self.config.limits;
                if !(1..=limits.paths).contains(&p.limit) {
                    return Err(format!("path limit must be between 1 and {}", limits.paths).into());
                }
                let paths = |outcome: Option<&str>| {
                    let mut steps = vec![("motiva", "attivita"), ("produce", "documento")];
                    if let Some(predicate) = outcome {
                        steps.push((predicate, "soluzione"));
                    }
                    view.corpus_typed_paths_page(&topic, &steps, p.limit, limits.path_edge_budget)
                };
                Ok(json!({
                    "revision":view.revision(), "documents":paths(None)?,
                    "proposed":paths(Some("propone"))?, "verified":paths(Some("verifica"))?
                }))
            }
            "corpus_traverse" => {
                let p: CorpusTraverse = serde_json::from_value(parameters)?;
                if p.hops > self.config.limits.traverse_hops {
                    return Err("hop limit exceeded".into());
                }
                let view = p.view.open(vault, context)?;
                let rows =
                    view.corpus_traverse(p.uid, p.predicate.as_deref(), p.hops, p.direction)?;
                Ok(json!({"revision": view.revision(), "relations": rows}))
            }
            "corpus_search" => {
                let p: Search = serde_json::from_value(parameters)?;
                let view = p.view.open(vault, context)?;
                let index = mounted.index(&view, context)?;
                let limit = p.limit.min(self.config.limits.search_hits);
                // One hit more than requested tells whether the answer was cut.
                let wanted = fetch(p.offset, limit)?;
                let (hits, next) = page(index.search(&p.query, wanted), p.offset, limit);
                let mut results = json!({
                    "revision": view.revision(),
                    "hits": hits,
                    "truncated": next.is_some()
                });
                next_offset(&mut results, "next_offset", next);
                if p.include_native {
                    let uids = view.search_node_text(&p.query, wanted)?;
                    let (uids, next) = page(uids.into_iter().collect(), p.offset, limit);
                    results["node_uids_truncated"] = json!(next.is_some());
                    results["node_uids"] = json!(uids);
                    next_offset(&mut results, "node_uids_next_offset", next);
                }
                Ok(results)
            }
            "corpus_knowledge_path" => {
                let p: KnowledgeQuery = serde_json::from_value(parameters)?;
                let view = p.view.open(vault, context)?;
                if p.query.trim().is_empty()
                    || !(1..=self.config.limits.knowledge_hits).contains(&p.limit)
                {
                    return Err(format!(
                        "knowledge path requires a nonempty query and a limit between 1 and {}",
                        self.config.limits.knowledge_hits
                    )
                    .into());
                }
                let encoder = mounted
                    .semantic
                    .as_ref()
                    .ok_or("semantic retrieval is not configured for this vault")?;
                let per_hit = self.config.limits.knowledge_paths_per_hit;
                crate::knowledge_path::search(vault, &view, &p.query, p.limit, per_hit, encoder)
            }
            "corpus_similar" => {
                let p: Search = serde_json::from_value(parameters)?;
                if p.include_native {
                    return Err("include_native is available for corpus_search".into());
                }
                let view = p.view.open(vault, context)?;
                let index = mounted.index(&view, context)?;
                let limit = p.limit.min(self.config.limits.search_hits);
                let found = index.similar(&p.query, fetch(p.offset, limit)?);
                let (hits, next) = page(found, p.offset, limit);
                let mut result = json!({"revision":view.revision(),"hits":hits});
                next_offset(&mut result, "next_offset", next);
                Ok(result)
            }
            _ => Err("unknown method".into()),
        }
    }
}

/// Items to read from the start for one page and the look-ahead item that says whether it goes on.
fn fetch(offset: usize, limit: usize) -> Result<usize> {
    Ok(offset
        .checked_add(limit)
        .and_then(|end| end.checked_add(1))
        .ok_or("offset is too large")?)
}

/// Add the offset of the next page to a response when there is one.
fn next_offset(result: &mut Value, field: &str, next: Option<usize>) {
    if let Some(next) = next {
        result[field] = json!(next);
    }
}

fn must_manage(permission: &Permission) -> Result<()> {
    if !permission.manage {
        return Err("management permission required".into());
    }
    Ok(())
}
fn must_write(permission: &Permission) -> Result<()> {
    if !permission.write {
        return Err("write permission required".into());
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Scope {
    #[serde(rename = "vault")]
    _vault: String,
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PurgeDocument {
    #[serde(rename = "vault")]
    _vault: String,
    key: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PackOriginals {
    #[serde(rename = "vault")]
    _vault: String,
    max: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VaultParams {
    #[serde(rename = "vault")]
    _vault: String,
}

#[derive(Deserialize)]
struct View {
    #[serde(rename = "vault")]
    _vault: String,
    #[serde(default)]
    branch: BranchId,
    revision: Option<RevSeq>,
}

impl View {
    fn open<'a>(
        &self,
        vault: &'a Vault,
        context: &ReadContext,
    ) -> Result<arco_core::GraphSnapshot<'a>> {
        Ok(vault.snapshot_for(self.branch, self.revision, context)?)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Traverse {
    #[serde(flatten)]
    view: View,
    uid: Uid,
    predicate: String,
    hops: usize,
    direction: Direction,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CorpusTraverse {
    #[serde(flatten)]
    view: View,
    uid: Uid,
    predicate: Option<String>,
    hops: usize,
    direction: Direction,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Node {
    #[serde(flatten)]
    view: View,
    uid: Uid,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateNode {
    #[serde(flatten)]
    view: View,
    uid: Uid,
    status: Option<arco_proto::EpistemicStatus>,
    horizon: Option<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edge {
    #[serde(flatten)]
    view: View,
    source: Uid,
    predicate: String,
    target: Uid,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MotifPath {
    #[serde(flatten)]
    view: View,
    vertices: Vec<Uid>,
    predicates: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Intersect {
    #[serde(flatten)]
    view: View,
    pattern: Pattern,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BatchParams {
    #[serde(flatten)]
    view: View,
    batch: GraphBatch,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    #[serde(flatten)]
    view: View,
    document: DocumentInput,
    document_format: Option<Format>,
    #[serde(default)]
    entity_refs: Vec<EntityRef>,
    #[serde(default)]
    expected: Option<ExpectedVersion>,
}

/// One document of `corpus_transaction`, with the fields `corpus_import` takes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Operation {
    document: DocumentInput,
    document_format: Option<Format>,
    #[serde(default)]
    entity_refs: Vec<EntityRef>,
    #[serde(default)]
    expected: Option<ExpectedVersion>,
    /// Number this new document with the next value of the named sequence (`{n}` in its key).
    #[serde(default)]
    sequence: Option<String>,
}

#[derive(Deserialize)]
struct SequenceQuery {
    #[serde(flatten)]
    view: View,
    sequence: String,
    #[serde(default)]
    after: u64,
    #[serde(default = "default_entity_limit")]
    limit: usize,
}

#[derive(Deserialize)]
struct SelectQuery {
    #[serde(flatten)]
    view: View,
    kind: String,
    #[serde(rename = "where")]
    condition: Option<Condition>,
    fields: Option<Vec<String>>,
    after: Option<Uid>,
    #[serde(default = "default_entity_limit")]
    limit: usize,
}

#[derive(Deserialize)]
struct FieldValuesQuery {
    #[serde(flatten)]
    view: View,
    field: String,
    kind: Option<String>,
    #[serde(default = "default_entity_limit")]
    limit: usize,
}

#[derive(Deserialize)]
struct Transaction {
    #[serde(flatten)]
    view: View,
    operations: Vec<Operation>,
}

#[derive(Deserialize)]
struct DocumentByKey {
    #[serde(flatten)]
    view: View,
    key: String,
}

/// `expected`: the UID of the active version, or "absent" for a key with no active version.
#[derive(Deserialize, Clone, Copy)]
#[serde(untagged)]
enum ExpectedVersion {
    Version(Uid),
    Word(ExpectedWord),
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum ExpectedWord {
    Absent,
}

impl From<ExpectedVersion> for arco_core::Expected {
    fn from(expected: ExpectedVersion) -> Self {
        match expected {
            ExpectedVersion::Version(uid) => Self::Version(uid),
            ExpectedVersion::Word(ExpectedWord::Absent) => Self::Absent,
        }
    }
}
/// `corpus_import` document: the original travels either as a JSON list of bytes or, more
/// compactly for large originals, as standard base64 in `original_base64`. Unknown fields are
/// ignored, as they were when this was a plain `CorpusInput`.
#[derive(Deserialize)]
struct DocumentInput {
    key: String,
    title: String,
    original: Option<Vec<u8>>,
    original_base64: Option<String>,
    ring: AccessRing,
    scope: ScopeId,
    segments: Vec<Segment>,
    claims: Vec<Claim>,
    /// The entity this document describes (from v0.8.0).
    subject: Option<Entity>,
    /// Fields of the subject: text, integer, boolean or null (from v0.8.0).
    fields: Option<BTreeMap<String, FieldValue>>,
}

impl DocumentInput {
    fn take_fields(&mut self) -> Result<Option<DocumentFields>> {
        match (self.subject.take(), self.fields.take()) {
            (Some(subject), fields) => Ok(Some(DocumentFields {
                subject,
                fields: fields.unwrap_or_default(),
            })),
            (None, None) => Ok(None),
            (None, Some(_)) => Err("document fields need a subject".into()),
        }
    }

    fn into_input(self) -> Result<CorpusInput> {
        let original = match (self.original, self.original_base64) {
            (Some(bytes), None) => bytes,
            (None, Some(text)) => base64::engine::general_purpose::STANDARD
                .decode(text)
                .map_err(|_| "original_base64 is not valid base64")?,
            _ => return Err("document needs exactly one of original and original_base64".into()),
        };
        Ok(CorpusInput {
            key: self.key,
            title: self.title,
            original,
            ring: self.ring,
            scope: self.scope,
            segments: self.segments,
            claims: self.claims,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CallContext {
    max_ring: Option<AccessRing>,
    allowed_scopes: Option<Vec<arco_proto::ScopeId>>,
}

/// The session's own context for commands outside `execute` (CLI import, export, sync).
pub(crate) fn session_context(vault: &Vault, permission: &Permission) -> Result<ReadContext> {
    call_scope(vault, permission, None)
}

/// The context of one call: the session's own (with every registered scope when it has
/// `all_scopes`), narrowed by the call's `context` field if present.
fn call_scope(vault: &Vault, permission: &Permission, call: Option<Value>) -> Result<ReadContext> {
    let mut context = permission.context.clone();
    if permission.all_scopes {
        context.allowed_scopes = vault.scope_ids()?;
    }
    let Some(call) = call else {
        return Ok(context);
    };
    let call: CallContext = serde_json::from_value(call)?;
    if let Some(ring) = call.max_ring {
        if ring > context.max_ring {
            return Err("call context ring exceeds the session".into());
        }
        context.max_ring = ring;
    }
    if let Some(mut scopes) = call.allowed_scopes {
        // The global scope 0 is always visible and needs no grant.
        scopes.retain(|scope| *scope != 0);
        scopes.sort_unstable();
        scopes.dedup();
        if let Some(scope) = scopes
            .iter()
            .find(|scope| context.allowed_scopes.binary_search(scope).is_err())
        {
            return Err(
                format!("call context scope {scope} is not allowed to this session").into(),
            );
        }
        context.allowed_scopes = scopes;
    }
    Ok(context)
}

fn default_limit() -> usize {
    50
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Search {
    #[serde(flatten)]
    view: View,
    query: String,
    #[serde(default = "default_limit")]
    limit: usize,
    #[serde(default)]
    offset: usize,
    #[serde(default)]
    include_native: bool,
}
fn default_knowledge_limit() -> usize {
    5
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct KnowledgeQuery {
    #[serde(flatten)]
    view: View,
    query: String,
    #[serde(default = "default_knowledge_limit")]
    limit: usize,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Relations {
    #[serde(flatten)]
    view: View,
    subject: Option<Uid>,
    #[serde(default = "default_limit")]
    limit: usize,
    #[serde(default)]
    offset: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DocumentLinks {
    #[serde(flatten)]
    view: View,
    source_key: Option<String>,
    target_key: Option<String>,
    #[serde(default = "default_limit")]
    limit: usize,
    #[serde(default)]
    offset: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Paths {
    #[serde(flatten)]
    view: View,
    topic: Entity,
    steps: Vec<String>,
    #[serde(default = "default_limit")]
    limit: usize,
    #[serde(default)]
    offset: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EntityRelationsQuery {
    #[serde(flatten)]
    view: View,
    entity: Entity,
    predicate: Option<String>,
    #[serde(default = "forward")]
    direction: Direction,
    #[serde(default = "default_entity_limit")]
    limit: usize,
    #[serde(default)]
    offset: usize,
}

fn forward() -> Direction {
    Direction::Forward
}

fn default_entity_limit() -> usize {
    100
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TopicContext {
    #[serde(flatten)]
    view: View,
    topic: String,
    #[serde(default = "default_limit")]
    limit: usize,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
enum BranchAction {
    List,
    Fork {
        branch: BranchId,
        name: String,
        premise: String,
        anchor_uid: Option<Uid>,
        policy: Option<BranchPolicy>,
    },
    Merge {
        branch: BranchId,
    },
    Discard {
        branch: BranchId,
        outcome: String,
    },
    Pin {
        branch: BranchId,
        revision: RevSeq,
    },
    Diff {
        branch: BranchId,
        revision: RevSeq,
        against_branch: BranchId,
        against_revision: Option<RevSeq>,
    },
    Prune {
        branch: BranchId,
        keep_last_revs: u64,
        keep_duration_ms: u64,
    },
}

fn branch_control(vault: &Vault, permission: &Permission, action: BranchAction) -> Result<Value> {
    let context = &permission.context;
    match action {
        BranchAction::List => Ok(serde_json::to_value(vault.branches_for(context)?)?),
        BranchAction::Fork {
            branch,
            name,
            premise,
            anchor_uid,
            policy,
        } => {
            must_write(permission)?;
            let record =
                vault.fork_for_session(branch, &name, &premise, anchor_uid, policy, context)?;
            Ok(serde_json::to_value(record)?)
        }
        BranchAction::Merge { branch } => {
            must_write(permission)?;
            let record = vault
                .branches_for(context)?
                .into_iter()
                .find(|r| r.branch_id == branch)
                .ok_or("unknown branch")?;
            vault.snapshot_for(record.parent_branch, None, context)?;
            Ok(json!({"revision":vault.merge(branch)?}))
        }
        BranchAction::Discard { branch, outcome } => {
            must_write(permission)?;
            vault.snapshot_for(branch, None, context)?;
            Ok(json!({"revision":vault.discard(branch,&outcome)?}))
        }
        BranchAction::Pin { branch, revision } => {
            must_write(permission)?;
            vault.snapshot_for(branch, Some(revision), context)?;
            vault.pin_rev(branch, revision)?;
            Ok(json!({"revision":revision}))
        }
        BranchAction::Prune {
            branch,
            keep_last_revs,
            keep_duration_ms,
        } => {
            must_manage(permission)?;
            vault.snapshot_for(branch, None, context)?;
            let result = vault.prune_window(
                branch,
                Windowed {
                    keep_last_revs,
                    keep_duration_ms,
                },
            )?;
            Ok(
                json!({"min_available":result.min_available,"removed_versions":result.removed_versions}),
            )
        }
        BranchAction::Diff {
            branch,
            revision,
            against_branch,
            against_revision,
        } => {
            let a = vault.snapshot_for(branch, Some(revision), context)?;
            let b = vault.snapshot_for(against_branch, against_revision, context)?;
            Ok(serde_json::to_value(a.diff(&b)?)?)
        }
    }
}
