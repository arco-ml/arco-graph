//! The service: the vaults it has mounted, the sessions, and `execute`, which runs one call
//! of the registry (`methods.rs`) for a session. Configuration is in `config.rs`; transports
//! (MCP over stdio, HTTP, HTTPS) and the CLI only call `execute`.
use std::{
    collections::{BTreeMap, VecDeque},
    path::Path,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
};

use arco_core::{PersistMode, Vault, VaultOptions};
use arco_doc::{DocumentLinkProfile, ExtractionProfile, SearchIndex};
use arco_proto::{AccessRing, BranchId, ReadContext, RevSeq};
use serde::Deserialize;
use serde_json::Value;

use crate::config::{Config, Durability, Tokens};
pub use crate::config::{Permission, Session};
use crate::methods::{self, Call, Run, ViewCall};
use crate::owner;
use crate::packer::Packer;
use crate::semantic_encoder::SemanticEncoder;

pub type Result<T> = arco_doc::Result<T>;

struct SearchEntry {
    branch: BranchId,
    revision: RevSeq,
    context: ReadContext,
    index: Arc<SearchIndex>,
}

/// A vault opened by this process, with what the calls keep for it between requests.
pub struct Mounted {
    pub vault: Vault,
    search: Mutex<VecDeque<SearchEntry>>,
    search_indexes: usize,
    pub(crate) semantic: Option<SemanticEncoder>,
    pub(crate) packer: Option<Packer>,
}

impl Mounted {
    /// Forgets the lexical indexes kept for past views (after a purge).
    pub(crate) fn clear_search(&self) {
        if let Ok(mut cache) = self.search.lock() {
            cache.clear();
        }
    }

    /// The lexical index of this view, kept for the last views asked.
    pub(crate) fn index(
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
    pub(crate) config: Config,
    tokens: Tokens,
    mounted: Mutex<BTreeMap<String, Arc<Mounted>>>,
    /// Set by long-running transports: mounted vaults then pack originals in the background.
    background: AtomicBool,
    catalog: std::sync::OnceLock<Value>,
}

/// A comparison uses an already mounted vault, or a temporary offline reader. It must not
/// create a missing vault, build configured field indexes, write an owner note or start work.
pub(crate) enum ComparisonVault {
    Mounted(Arc<Mounted>),
    Offline(Box<Vault>),
}

impl ComparisonVault {
    pub(crate) fn vault(&self) -> &Vault {
        match self {
            Self::Mounted(m) => &m.vault,
            Self::Offline(v) => v,
        }
    }
}

impl Service {
    pub fn load(path: &Path) -> Result<Self> {
        let (config, tokens) = Config::load(path)?;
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

    pub(crate) fn https_listener(&self) -> Result<&crate::transport::https::Listener> {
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
            .get_or_init(|| crate::methods::catalog::tool_catalog(&self.config.limits))
    }

    pub fn max_request_bytes(&self) -> u64 {
        self.config
            .max_request_bytes
            .unwrap_or(crate::transport::MAX_INPUT)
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

    /// Refuse a call that removes history from a vault configured with `keep_history`.
    pub(crate) fn history_may_shrink(&self, vault: &str, what: &str) -> crate::Result<()> {
        if self
            .config
            .vaults
            .get(vault)
            .is_some_and(|config| config.keep_history)
        {
            return Err(format!(
                "{what} is refused: vault {vault} keeps its history (\"keep_history\": true)"
            )
            .into());
        }
        Ok(())
    }

    /// How a configured vault is opened: its durability and options.
    pub(crate) fn vault_options(&self, name: &str) -> Result<(PersistMode, VaultOptions)> {
        Ok(open_options(
            self.config.vaults.get(name).ok_or("unknown vault")?,
        ))
    }

    /// Makes the empty vault of `name` where there is none, without mounting it.
    pub(crate) fn create_empty(&self, name: &str) -> Result<()> {
        let config = self.config.vaults.get(name).ok_or("unknown vault")?;
        if !config.path.exists() {
            let (durability, options) = open_options(config);
            Vault::open_with_options(&config.path, durability, options)?.flush()?;
        }
        Ok(())
    }

    /// Where the backups of a vault go: `backups/<name>` beside the vault folder.
    pub(crate) fn backups_folder(&self, name: &str) -> Result<std::path::PathBuf> {
        let path = &self.config.vaults.get(name).ok_or("unknown vault")?.path;
        Ok(path
            .parent()
            .ok_or("vault has no parent")?
            .join("backups")
            .join(name))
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
        let (durability, options) = open_options(config);
        let opened = match Vault::open_with_options(&config.path, durability, options) {
            Err(error) if error.is_locked() => {
                return Err(owner::locked_message(&config.path).into());
            }
            // E-94e0b29d0a08 (coord-01, b6321642): the names go only to management; the
            // others learn how many there are.
            Err(arco_core::Error::SharedZoneHolds { count, .. }) if !permission.manage => {
                return Err(arco_core::Error::SharedZoneHolds {
                    count,
                    names: Vec::new(),
                }
                .into());
            }
            opened => opened?,
        };
        // Builds the index of a field declared since the last mount; no write when unchanged.
        opened.index_fields(&config.field_indexes)?;
        // G7: a copy subscribed before the mark gets it at its first opening. A state that
        // cannot be read does not stop the reads: the writes refuse it, and say why.
        if let Ok(Some(found)) = crate::cli::layer::subscribed(self, name)
            && let Some(copy) = found.mark()
        {
            opened.mark_layer_copy(Some(copy))?;
        }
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

    pub(crate) fn comparison_vault(
        &self,
        session: &Session,
        name: &str,
    ) -> Result<Option<ComparisonVault>> {
        session.permission(name)?;
        let config = self.config.vaults.get(name).ok_or("unknown vault")?;
        if let Some(mounted) = self
            .mounted
            .lock()
            .map_err(|_| "vault manager unavailable")?
            .get(name)
        {
            return Ok(Some(ComparisonVault::Mounted(Arc::clone(mounted))));
        }
        if !config.path.join("version").is_file() {
            return Ok(None);
        }
        let (durability, options) = open_options(config);
        let opened = match Vault::open_with_options(&config.path, durability, options) {
            Err(error) if error.is_locked() => {
                return Err(owner::locked_message(&config.path).into());
            }
            other => other?,
        };
        Ok(Some(ComparisonVault::Offline(Box::new(opened))))
    }

    /// Unmounts a vault nobody else is using; the caller has checked the permission.
    pub(crate) fn unmount(&self, name: &str) -> Result<bool> {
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

    /// The vaults this process has mounted, while the caller holds the lock.
    pub(crate) fn mounts(&self) -> Result<MutexGuard<'_, BTreeMap<String, Arc<Mounted>>>> {
        Ok(self
            .mounted
            .lock()
            .map_err(|_| "vault manager unavailable")?)
    }

    /// Runs one call of the registry for a session: the vault must be granted, the call must
    /// exist, its permission is checked before it runs, and a call on a view runs in the
    /// session's context narrowed by the call's `context`.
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
        let method = methods::find(method).ok_or("unknown method")?;
        match method.run {
            Run::Vault(run) => {
                if call_context.is_some() {
                    return Err("this tool does not take a call context".into());
                }
                method.access.check(permission)?;
                if methods::changes_content(method) {
                    crate::cli::layer::writable(self, session, &name)?;
                }
                let call = Call {
                    service: self,
                    session,
                    vault: &name,
                    permission,
                };
                run(&call, parameters)
            }
            Run::View(run) => {
                let mounted = self.vault(session, &name)?;
                let narrowed;
                let permission = if permission.all_scopes || call_context.is_some() {
                    narrowed = Permission {
                        context: call_scope(&mounted.vault, permission, call_context)?,
                        all_scopes: false,
                        write: permission.write,
                        manage: permission.manage,
                    };
                    &narrowed
                } else {
                    permission
                };
                method.access.check(permission)?;
                if methods::changes_content(method) {
                    crate::cli::layer::writable(self, session, &name)?;
                }
                let call = ViewCall {
                    call: Call {
                        service: self,
                        session,
                        vault: &name,
                        permission,
                    },
                    mounted: &mounted,
                };
                run(&call, parameters)
            }
        }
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

fn open_options(config: &crate::config::VaultConfig) -> (PersistMode, VaultOptions) {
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
    options.full_active_set_recompute = config.full_active_set_recompute;
    if let Some(mb) = config.cache_mb {
        options.block_cache_bytes = mb << 20;
    }
    options.main_branch_ring = config.main_branch_ring;
    options.shared_zone = config.shared_zone;
    (durability, options)
}
