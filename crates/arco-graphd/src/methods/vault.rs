//! Calls on a vault as a whole: mount, unmount, status, packing the originals, purging a key.
//! They take no call context.
use arco_proto::BranchId;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Access, Call, Method, Run};
use crate::Result;
use crate::packer::Packer;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VaultParams {
    #[serde(rename = "vault")]
    _vault: String,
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
struct SetProject {
    #[serde(rename = "vault")]
    _vault: String,
    project: String,
    #[serde(default)]
    replace: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RestoreSequence {
    #[serde(rename = "vault")]
    _vault: String,
    #[serde(default)]
    branch: BranchId,
    sequence: String,
    last: u64,
    entries: Vec<SequenceEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SequenceEntry {
    number: u64,
    key: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PurgeDocument {
    #[serde(rename = "vault")]
    _vault: String,
    key: Option<String>,
    keys: Option<Vec<String>>,
}

pub(super) const MOUNT: Method = Method {
    name: "vault_mount",
    description: "Mount an authorized configured vault",
    access: Access::Manage,
    required: &[],
    optional: &[],
    schema: None,
    federation: false,
    run: Run::Vault(mount),
};

fn mount(call: &Call<'_>, parameters: Value) -> Result<Value> {
    serde_json::from_value::<VaultParams>(parameters)?;
    call.service.vault(call.session, call.vault)?;
    Ok(json!({"mounted":true}))
}

pub(super) const STATUS: Method = Method {
    name: "vault_status",
    description: "Report vault status",
    access: Access::Read,
    required: &[],
    optional: &[],
    schema: None,
    federation: false,
    run: Run::Vault(status),
};

fn status(call: &Call<'_>, parameters: Value) -> Result<Value> {
    serde_json::from_value::<VaultParams>(parameters)?;
    let mounts = call.service.mounts()?;
    let mounted = mounts.get(call.vault);
    let disk_bytes = if call.permission.manage {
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
    let originals = call
        .service
        .config
        .vaults
        .get(call.vault)
        .and_then(|vault| vault.codec)
        .map(|codec| json!({"codec":codec.name(),"level":codec.level(),"progress":progress}));
    // K3: the project the shared knowledge of this vault is exported under, while it is mounted.
    let project = mounted
        .map(|mounted| mounted.vault.project())
        .transpose()?
        .flatten();
    // G10: the block cache the mounted vault was opened with, so `cache_mb` can be checked.
    let cache_bytes = mounted.map(|mounted| mounted.vault.block_cache_capacity());
    let mut status = json!({"mounted":mounted.is_some(),"disk_bytes":disk_bytes,
        "cache_bytes":cache_bytes,"originals":originals,"project":project});
    if let Some(mounted) = mounted {
        status["purges"] = json!(mounted.vault.purges()?);
    }
    // R-015: restores that stopped halfway, among the branches this call sees, while mounted.
    if let Some(mounted) = mounted {
        let incomplete: Vec<_> = mounted
            .vault
            .branches_for(&call.permission.context)?
            .iter()
            .filter(|record| arco_doc::incomplete_restore(record))
            .map(|record| record.branch_id)
            .collect();
        if !incomplete.is_empty() {
            status["incomplete_restores"] = json!(incomplete);
        }
    }
    Ok(status)
}

pub(super) const SET_PROJECT: Method = Method {
    name: "vault_set_project",
    description: "Set the project of the vault, under which its shared knowledge is exported (K3). Changing it needs replace, and writes a register line",
    access: Access::Manage,
    required: &["project"],
    optional: &["replace"],
    schema: Some(set_project_schema),
    federation: false,
    run: Run::Vault(set_project),
};

fn set_project_schema(schema: &mut Value, _: &crate::limits::Limits) {
    schema["properties"]["project"] = json!({"type":"string",
        "description":"Lowercase ASCII letters and digits, with - _ or ."});
    schema["properties"]["replace"] = json!({"type":"boolean",
        "description":"Needed to change a project already set; the change writes a register line"});
}

fn set_project(call: &Call<'_>, parameters: Value) -> Result<Value> {
    let p: SetProject = serde_json::from_value(parameters)?;
    let mounted = call.service.vault(call.session, call.vault)?;
    let by = call
        .service
        .config
        .sessions
        .iter()
        .find(|(_, session)| std::ptr::eq(*session, call.session))
        .map_or("sconosciuta", |(name, _)| name.as_str());
    Ok(serde_json::to_value(
        mounted.vault.set_project(&p.project, p.replace, by)?,
    )?)
}

pub(super) const UNMOUNT: Method = Method {
    name: "vault_unmount",
    description: "Unmount a configured vault",
    access: Access::Manage,
    required: &[],
    optional: &[],
    schema: None,
    federation: false,
    run: Run::Vault(unmount),
};

fn unmount(call: &Call<'_>, parameters: Value) -> Result<Value> {
    serde_json::from_value::<VaultParams>(parameters)?;
    Ok(json!({"unmounted":call.service.unmount(call.vault)?}))
}

pub(super) const PACK_ORIGINALS: Method = Method {
    name: "vault_pack_originals",
    description: "Pack LZ4 originals with the vault's configured codec now",
    access: Access::Manage,
    required: &[],
    optional: &["max"],
    schema: None,
    federation: false,
    run: Run::Vault(pack_originals),
};

fn pack_originals(call: &Call<'_>, parameters: Value) -> Result<Value> {
    let p: PackOriginals = serde_json::from_value(parameters)?;
    let mounted = call.service.vault(call.session, call.vault)?;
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
    Ok(json!({
        "codec": packer.codec.name(), "level": packer.codec.level(),
        "packed": report.packed, "stored": report.stored,
        "raw_bytes": report.raw_bytes, "packed_bytes": report.packed_bytes,
        "done": report.done, "compacted": report.compacted, "millis": report.millis,
    }))
}

pub(super) const BACKUP: Method = Method {
    name: "vault_backup",
    description: "Back up the vault while it serves, into its backups folder, keeping 7 daily and 4 weekly copies (management only)",
    access: Access::Manage,
    required: &[],
    optional: &["keep"],
    schema: None,
    federation: false,
    run: Run::Vault(backup),
};

fn backup(call: &Call<'_>, params: Value) -> Result<Value> {
    let keep = params["keep"].as_bool().unwrap_or(false);
    let (_, options) = call.service.vault_options(call.vault)?;
    let folder = call.service.backups_folder(call.vault)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis();
    let mounted = call.service.vault(call.session, call.vault)?;
    let report = mounted
        .vault
        .backup_into(&folder, &options, u64::try_from(now)?, keep)?;
    Ok(serde_json::to_value(report)?)
}

pub(super) const PURGE: Method = Method {
    name: "corpus_purge",
    description: "Remove a document key, or a list of keys at once, for good from every branch, revision and export (management only)",
    access: Access::Manage,
    required: &[],
    optional: &["key", "keys"],
    schema: Some(purge_schema),
    federation: false,
    run: Run::Vault(purge),
};

fn purge_schema(schema: &mut Value, _limits: &crate::limits::Limits) {
    schema["properties"]["keys"] = json!({"type":"array","minItems":1,"items":{"type":"string"},
        "description":"Keys purged together: one write and one compaction, all or nothing. Give key or keys, not both"});
}

/// Removes the keys from every branch and revision, whatever the session sees.
fn purge(call: &Call<'_>, parameters: Value) -> Result<Value> {
    let p: PurgeDocument = serde_json::from_value(parameters)?;
    call.service
        .history_may_shrink(call.vault, "corpus_purge")?;
    let mounted = call.service.vault(call.session, call.vault)?;
    let report = match (p.key, p.keys) {
        (Some(key), None) => mounted.vault.purge_document(&key)?,
        (None, Some(keys)) => mounted.vault.purge_documents(&keys)?,
        _ => return Err("corpus_purge takes either key or keys".into()),
    };
    mounted.clear_search();
    Ok(serde_json::to_value(report)?)
}

pub(super) const SEQUENCE_RESTORE: Method = Method {
    name: "corpus_sequence_restore",
    description: "Recreate a sequence from documents already numbered in their key, so the next numbered document takes last + 1 (management only)",
    access: Access::Manage,
    required: &["sequence", "last", "entries"],
    optional: &["branch"],
    schema: Some(sequence_restore_schema),
    federation: false,
    run: Run::Vault(sequence_restore),
};

fn sequence_restore_schema(schema: &mut Value, _limits: &crate::limits::Limits) {
    schema["properties"]["last"] = json!({"type":"integer","minimum":1,
        "description":"The last number the sequence gave; the next numbered document takes last + 1"});
    schema["properties"]["entries"] = json!({"type":"array","description":
        "The documents that took each number, from 1 to last; numbers may be missing; no number and no key may appear twice. Every key must be a document of the branch",
        "items":{"type":"object","additionalProperties":false,"required":["number","key"],
            "properties":{"number":{"type":"integer","minimum":1},"key":{"type":"string"}}}});
}

/// For a move from another store: the rows keep their numbers, and the sequence goes on from
/// `last`. Refused when `last` is 0, when a number or a key appears twice in `entries`, when the
/// sequence already exists in the branch, when a number is 0 or above `last`, or when a key is
/// not a document of the branch (the last three are the core's checks, see sequence.rs).
fn sequence_restore(call: &Call<'_>, parameters: Value) -> Result<Value> {
    let p: RestoreSequence = serde_json::from_value(parameters)?;
    let mounted = call.service.vault(call.session, call.vault)?;
    let entries: Vec<(u64, String)> = p
        .entries
        .into_iter()
        .map(|entry| (entry.number, entry.key))
        .collect();
    // last 0 restores nothing, and the core would take it again and again, each time with a
    // new empty revision.
    if p.last == 0 {
        return Err("last must be at least 1: there is nothing to restore".into());
    }
    // Two keys for one number would leave only the last, and one key under two numbers would
    // put the same document twice in the sequence: an ambiguous restore is refused.
    let mut numbers = std::collections::BTreeSet::new();
    let mut keys = std::collections::BTreeSet::new();
    for (number, key) in &entries {
        if !numbers.insert(*number) {
            return Err(format!("sequence number {number} appears twice in entries").into());
        }
        if !keys.insert(key.as_str()) {
            return Err(format!("key {key} appears twice in entries").into());
        }
    }
    let revision = mounted
        .vault
        .restore_sequence(p.branch, &p.sequence, p.last, &entries)?;
    Ok(
        json!({"sequence":p.sequence,"branch":p.branch,"last":p.last,
        "entries":entries.len(),"revision":revision}),
    )
}
