//! The registry of the service's calls. Each call is declared once, next to its code, with its
//! name, description, parameters, the permission it needs and where it runs. Dispatch
//! (`Service::execute`), the MCP catalog, the permission check and the calls served to
//! federation peers all come from [`METHODS`]; nothing else lists the calls.
//!
//! The order of [`METHODS`] is the order of the MCP catalog.
use arco_core::{GraphSnapshot, Vault};
use arco_proto::{BranchId, ReadContext, RevSeq};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::Result;
use crate::limits::Limits;
use crate::service::{Mounted, Permission, Service, Session};

mod branch;
pub(crate) mod catalog;
mod corpus_read;
mod corpus_write;
mod federation;
mod graph;
mod search;
mod vault;

/// What a call may do, checked by `Service::execute` before the call runs.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Access {
    Read,
    Write,
    Manage,
    /// The call has actions that need different permissions; its own code declares them in
    /// one table (`branch_control`).
    PerAction,
}

impl Access {
    pub(crate) fn check(self, permission: &Permission) -> Result<()> {
        match self {
            Self::Write if !permission.write => Err("write permission required".into()),
            Self::Manage if !permission.manage => Err("management permission required".into()),
            _ => Ok(()),
        }
    }
}

/// Where a call runs.
#[derive(Clone, Copy)]
pub(crate) enum Run {
    /// On the vault as a whole, with the session's own permission: it takes no call context and
    /// mounts the vault itself if it needs it.
    Vault(fn(&Call<'_>, Value) -> Result<Value>),
    /// On the mounted vault, in the session's context narrowed by the call's `context`.
    View(fn(&ViewCall<'_>, Value) -> Result<Value>),
}

pub(crate) struct Method {
    pub(crate) name: &'static str,
    pub(crate) description: &'static str,
    pub(crate) access: Access,
    /// Parameters besides `vault`, for the MCP input schema.
    pub(crate) required: &'static [&'static str],
    pub(crate) optional: &'static [&'static str],
    /// Changes to the generated input schema: maxima from the configured limits, variants.
    pub(crate) schema: Option<fn(&mut Value, &Limits)>,
    /// Also served to federation peers on the HTTPS listener.
    pub(crate) federation: bool,
    pub(crate) run: Run,
}

/// A call on a vault: the service, the calling session, the vault's name and its permission.
pub(crate) struct Call<'a> {
    pub(crate) service: &'a Service,
    pub(crate) session: &'a Session,
    pub(crate) vault: &'a str,
    pub(crate) permission: &'a Permission,
}

/// A call on a mounted vault; `call.permission` carries the context of this call.
pub(crate) struct ViewCall<'a> {
    pub(crate) call: Call<'a>,
    pub(crate) mounted: &'a Mounted,
}

impl ViewCall<'_> {
    pub(crate) fn vault(&self) -> &Vault {
        &self.mounted.vault
    }

    pub(crate) fn context(&self) -> &ReadContext {
        &self.call.permission.context
    }

    pub(crate) fn limits(&self) -> &Limits {
        &self.call.service.config.limits
    }
}

/// Every call, in the order of the MCP catalog.
pub(crate) const METHODS: &[&Method] = &[
    &vault::MOUNT,
    &vault::STATUS,
    &branch::SCOPE_REGISTER,
    &vault::UNMOUNT,
    &vault::PACK_ORIGINALS,
    &vault::PURGE,
    &vault::BACKUP,
    &vault::SET_PROJECT,
    &graph::PUT_BATCH,
    &graph::UPDATE_NODE,
    &graph::GET_NODE,
    &graph::GET_EDGE,
    &graph::INDEX_MOTIF,
    &graph::TRAVERSE,
    &graph::PATTERN_INTERSECT,
    &graph::ORTHOGONAL_GUARD,
    &federation::NEIGHBORS,
    &federation::PROBE,
    &graph::GET_RAW_BLOB,
    &branch::CONTROL,
    &search::SEARCH,
    &search::KNOWLEDGE_PATH,
    &search::SIMILAR,
    &corpus_read::TRAVERSE,
    &corpus_read::RELATIONS,
    &corpus_read::DOCUMENT_LINKS,
    &corpus_read::ENTITY_RELATIONS,
    &corpus_read::PATHS,
    &corpus_read::TOPIC_CONTEXT,
    &corpus_write::IMPORT,
    &corpus_write::TRANSACTION,
    &corpus_read::SEQUENCE,
    &vault::SEQUENCE_RESTORE,
    &corpus_read::DOCUMENT,
    &corpus_read::DOCUMENTS,
    &corpus_read::SELECT,
    &corpus_read::FIELD_VALUES,
];

/// G7: the calls that change what a vault holds, refused on the read-only copy of a layer.
/// `branch_control` decides action by action.
pub(crate) fn changes_content(method: &Method) -> bool {
    method.access == Access::Write
        || matches!(method.name, "corpus_purge" | "corpus_sequence_restore")
}

pub(crate) fn find(name: &str) -> Option<&'static Method> {
    METHODS.iter().copied().find(|method| method.name == name)
}

// Shared by the calls that read a view.

const VIEW: &[&str] = &["branch", "revision"];

/// `branch` and `revision` of a call that reads a view of the vault.
#[derive(Deserialize)]
struct View {
    #[serde(rename = "vault")]
    _vault: String,
    #[serde(default)]
    branch: BranchId,
    revision: Option<RevSeq>,
}

impl View {
    fn open<'a>(&self, vault: &'a Vault, context: &ReadContext) -> Result<GraphSnapshot<'a>> {
        Ok(vault.snapshot_for(self.branch, self.revision, context)?)
    }

    /// Mutations go to the head of the branch, never to a past revision.
    fn current(&self) -> Result<()> {
        if self.revision.is_some() {
            return Err("mutations target the current branch".into());
        }
        Ok(())
    }
}

fn default_limit() -> usize {
    50
}

fn default_entity_limit() -> usize {
    100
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

/// A `limit` schema between 1 and a configured maximum.
fn limit_schema(maximum: usize, default: usize) -> Value {
    json!({"type":"integer","minimum":1,"maximum":maximum,"default":default})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_call_is_declared_once_and_vault_calls_are_the_ones_without_context() {
        let mut names: Vec<_> = METHODS.iter().map(|m| m.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), METHODS.len());
        let vault: Vec<_> = METHODS
            .iter()
            .filter(|m| matches!(m.run, Run::Vault(_)))
            .map(|m| m.name)
            .collect();
        assert_eq!(
            vault,
            [
                "vault_mount",
                "vault_status",
                "vault_unmount",
                "vault_pack_originals",
                "corpus_purge",
                "vault_backup",
                "vault_set_project",
                "graph_federation_probe",
                "corpus_sequence_restore"
            ]
        );
        let federation: Vec<_> = METHODS
            .iter()
            .filter(|m| m.federation)
            .map(|m| m.name)
            .collect();
        assert_eq!(
            federation,
            ["graph_federated_neighbors", "graph_federation_probe"]
        );
    }
}
