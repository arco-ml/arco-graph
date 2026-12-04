use std::{fs, io::Write, path::Path};

use arco_core::{CorpusInput, Vault};
use arco_proto::{AccessRing, BranchId, ReadContext, ScopeId};
use serde::{Deserialize, Serialize};

use crate::{
    DocumentLinkProfile, ExtractionProfile, Format, Result, extract_with_profile,
    markdown_document_links,
};

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncOutcome {
    Current,
    Imported,
    Exported,
    Conflict,
}

#[derive(Serialize, Deserialize)]
struct Prior {
    path: std::path::PathBuf,
    document: String,
    vault: std::path::PathBuf,
    branch: BranchId,
    hash: String,
}

fn optional(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(())
}

fn hash(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

pub struct SyncBinding<'a> {
    pub branch: BranchId,
    pub key: &'a str,
    pub path: &'a Path,
    pub state_path: &'a Path,
    pub ring: AccessRing,
    pub scope: ScopeId,
}

pub fn sync_markdown(
    vault: &Vault,
    context: &ReadContext,
    binding: SyncBinding<'_>,
) -> Result<SyncOutcome> {
    sync_markdown_with_profile(vault, context, binding, ExtractionProfile::default())
}

pub fn sync_markdown_with_profile(
    vault: &Vault,
    context: &ReadContext,
    binding: SyncBinding<'_>,
    profile: ExtractionProfile,
) -> Result<SyncOutcome> {
    sync_markdown_with_profiles(
        vault,
        context,
        binding,
        profile,
        DocumentLinkProfile::default(),
    )
}

pub fn sync_markdown_with_profiles(
    vault: &Vault,
    context: &ReadContext,
    binding: SyncBinding<'_>,
    profile: ExtractionProfile,
    references: DocumentLinkProfile,
) -> Result<SyncOutcome> {
    profile.validate()?;
    let SyncBinding {
        branch,
        key,
        path,
        state_path,
        ring,
        scope,
    } = binding;
    if Format::for_path(path) != Some(Format::Markdown) {
        return Err("sync requires a Markdown path".into());
    }
    let path_parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .canonicalize()?;
    let path = path_parent.join(path.file_name().ok_or("missing filename")?);
    if fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err("sync requires a regular Markdown file".into());
    }
    let state: Option<Prior> = optional(state_path)?
        .map(|bytes| serde_json::from_slice(&bytes))
        .transpose()?;
    if state.as_ref().is_some_and(|prior| {
        prior.document != key
            || prior.path != path
            || prior.vault != vault.path()
            || prior.branch != branch
    }) {
        return Err("sync state belongs to another binding".into());
    }
    let view = vault.snapshot_for(branch, None, context)?;
    let remote = view.corpus_document_node(key)?;
    if remote
        .as_ref()
        .is_some_and(|(_, node)| node.access_ring != ring || node.scope_id != scope)
    {
        return Err("sync classification differs from the document".into());
    }
    if ring > context.max_ring || (scope != 0 && !context.allowed_scopes.contains(&scope)) {
        return Err("sync classification is outside this context".into());
    }
    let expected_uid = remote.map(|(uid, _)| uid);
    let remote = expected_uid
        .map(|uid| view.original(uid))
        .transpose()?
        .flatten();
    let local = optional(&path)?;
    let left = local.as_deref().map(hash);
    let right = remote.as_deref().map(hash);
    let old = state.as_ref().map(|prior| &prior.hash);
    let (outcome, digest) = if left == right {
        (SyncOutcome::Current, left)
    } else if right.as_ref() == old && local.is_some() {
        let original = local.ok_or("missing local content")?;
        let title = path
            .file_name()
            .and_then(|v| v.to_str())
            .ok_or("non-UTF-8 filename")?;
        let (segments, claims) = extract_with_profile(Format::Markdown, title, &original, profile)?;
        let links = markdown_document_links(key, std::str::from_utf8(&original)?, references);
        let imported = vault.import_document_if_with_links(
            branch,
            CorpusInput {
                key: key.into(),
                title: title.into(),
                original,
                ring,
                scope,
                segments,
                claims,
            },
            expected_uid,
            links,
        );
        if matches!(&imported, Err(arco_core::Error::MergeConflict(_))) {
            return Ok(SyncOutcome::Conflict);
        }
        imported?;
        (SyncOutcome::Imported, left)
    } else if left.as_ref() == old && remote.is_some() {
        let bytes = remote.ok_or("missing remote content")?;
        if optional(&path)?.as_deref().map(hash) != left {
            return Ok(SyncOutcome::Conflict);
        }
        atomic_write(&path, &bytes)?;
        (SyncOutcome::Exported, right)
    } else {
        return Ok(SyncOutcome::Conflict);
    };
    if let Some(hash) = digest
        && state.as_ref().is_none_or(|previous| previous.hash != hash)
    {
        let bytes = serde_json::to_vec(&Prior {
            path,
            document: key.into(),
            vault: vault.path().to_path_buf(),
            branch,
            hash,
        })?;
        atomic_write(state_path, &bytes)?;
    }
    Ok(outcome)
}
