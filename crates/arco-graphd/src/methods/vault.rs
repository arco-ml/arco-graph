//! Calls on a vault as a whole: mount, unmount, status, packing the originals, purging a key.
//! They take no call context.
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
struct PurgeDocument {
    #[serde(rename = "vault")]
    _vault: String,
    key: String,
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
    Ok(json!({"mounted":mounted.is_some(),"disk_bytes":disk_bytes,"originals":originals}))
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

pub(super) const PURGE: Method = Method {
    name: "corpus_purge",
    description: "Remove a document key for good from every branch, revision and export (management only)",
    access: Access::Manage,
    required: &["key"],
    optional: &[],
    schema: None,
    federation: false,
    run: Run::Vault(purge),
};

/// Removes the key from every branch and revision, whatever the session sees.
fn purge(call: &Call<'_>, parameters: Value) -> Result<Value> {
    let p: PurgeDocument = serde_json::from_value(parameters)?;
    call.service
        .history_may_shrink(call.vault, "corpus_purge")?;
    let mounted = call.service.vault(call.session, call.vault)?;
    let report = mounted.vault.purge_document(&p.key)?;
    mounted.clear_search();
    Ok(serde_json::to_value(report)?)
}
