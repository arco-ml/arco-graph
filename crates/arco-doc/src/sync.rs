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

/// Points of an export where a test puts a second writer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// After the hash check, before the local file is moved aside.
    Checked,
    /// After the local file is moved aside, before the new content is written.
    MovedAside,
}

#[cfg(test)]
type Hook = Option<Box<dyn FnMut(Stage)>>;

#[cfg(test)]
thread_local! {
    static SECOND_WRITER: std::cell::RefCell<Hook> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
fn second_writer(stage: Stage) {
    SECOND_WRITER.with(|hook| {
        if let Some(hook) = hook.borrow_mut().as_mut() {
            hook(stage);
        }
    });
}

#[cfg(not(test))]
fn second_writer(_: Stage) {}

/// Replaces the local file with `bytes` only if it still holds what the sync saw (`expected`,
/// `None` for no file). Without a lock, which Windows and Linux do not share: the file is moved
/// aside with an atomic rename, which takes what is there at that instant; its hash is checked;
/// the new content goes in with a write that does not overwrite. False is a conflict: another
/// writer's content stays in place. A file moved aside that is not ours goes back; if someone
/// recreated the file meanwhile, it stays beside it as `<file>.arco-sync-<pid>-<n>`.
fn replace_if_unchanged(path: &Path, expected: Option<&str>, bytes: &[u8]) -> Result<bool> {
    static ASIDE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    second_writer(Stage::Checked);
    let aside = match expected {
        None => None,
        Some(expected) => {
            let n = ASIDE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let mut name = path.file_name().ok_or("missing filename")?.to_owned();
            name.push(format!(".arco-sync-{}-{n}", std::process::id()));
            let aside = parent.join(name);
            // A file gone, or held open without sharing on Windows, is a change of someone else.
            if fs::rename(path, &aside).is_err() {
                return Ok(false);
            }
            if hash(&fs::read(&aside)?) != expected {
                if fs::hard_link(&aside, path).is_ok() {
                    fs::remove_file(&aside)?;
                }
                return Ok(false);
            }
            Some(aside)
        }
    };
    second_writer(Stage::MovedAside);
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    if temp.persist_noclobber(path).is_err() {
        // Someone wrote the file after it was moved aside: theirs stays. Ours, which is the
        // content of the last sync and so also in the vault, is not needed beside it.
        if let Some(aside) = aside {
            fs::remove_file(aside)?;
        }
        return Ok(false);
    }
    if let Some(aside) = aside {
        fs::remove_file(aside)?;
    }
    Ok(true)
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
        if !replace_if_unchanged(&path, left.as_deref(), &bytes)? {
            return Ok(SyncOutcome::Conflict);
        }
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

#[cfg(test)]
mod tests {
    use arco_core::PersistMode;

    use super::*;

    fn input(bytes: &[u8]) -> CorpusInput {
        let (segments, claims) = crate::extract(Format::Markdown, "note", bytes).unwrap();
        CorpusInput {
            key: "note".into(),
            title: "note".into(),
            original: bytes.to_vec(),
            ring: AccessRing::Public,
            scope: 0,
            segments,
            claims,
        }
    }

    /// A synced note changed in the vault, and a second writer saving at `stage` (never with
    /// `None`). Gives the outcome, the file on disk, whether the sync state moved, and the other
    /// files left in the folder.
    fn export_with_second_writer(
        stage: Option<Stage>,
    ) -> (SyncOutcome, Vec<u8>, bool, Vec<String>) {
        let dir = tempfile::tempdir().unwrap();
        let vault_dir = tempfile::tempdir().unwrap();
        let vault = Vault::open(vault_dir.path(), PersistMode::Buffer).unwrap();
        let path = dir.path().join("note.md");
        let state = dir.path().join("state.json");
        let context = ReadContext::default();
        std::fs::write(&path, b"# Prima\n").unwrap();
        let sync = || {
            sync_markdown(
                &vault,
                &context,
                SyncBinding {
                    branch: 0,
                    key: "note",
                    path: &path,
                    state_path: &state,
                    ring: AccessRing::Public,
                    scope: 0,
                },
            )
            .unwrap()
        };
        assert_eq!(sync(), SyncOutcome::Imported);
        vault.import_document(0, input(b"# Dal vault\n")).unwrap();
        let before = std::fs::read(&state).unwrap();
        let target = path.clone();
        SECOND_WRITER.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move |now| {
                if Some(now) == stage {
                    std::fs::write(&target, b"# Di un altro\n").unwrap();
                }
            }));
        });
        let outcome = sync();
        SECOND_WRITER.with(|hook| *hook.borrow_mut() = None);
        let mut left: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name != "note.md" && name != "state.json")
            .collect();
        left.sort();
        (
            outcome,
            std::fs::read(&path).unwrap(),
            std::fs::read(&state).unwrap() != before,
            left,
        )
    }

    /// R-015: a save between the hash check and the replacement was covered by the export.
    #[test]
    fn a_save_after_the_check_is_a_conflict_and_stays() {
        let (outcome, file, moved, left) = export_with_second_writer(Some(Stage::Checked));
        assert_eq!(outcome, SyncOutcome::Conflict);
        assert_eq!(file, b"# Di un altro\n");
        assert!(!moved, "the sync state moved");
        assert!(left.is_empty(), "{left:?}");
    }

    /// R-015: a file recreated after the old one was moved aside is not overwritten.
    #[test]
    fn a_file_recreated_before_the_write_is_a_conflict_and_stays() {
        let (outcome, file, moved, left) = export_with_second_writer(Some(Stage::MovedAside));
        assert_eq!(outcome, SyncOutcome::Conflict);
        assert_eq!(file, b"# Di un altro\n");
        assert!(!moved, "the sync state moved");
        assert!(left.is_empty(), "{left:?}");
    }

    #[test]
    fn without_a_second_writer_the_export_replaces_the_file_and_leaves_nothing_beside() {
        let (outcome, file, moved, left) = export_with_second_writer(None);
        assert_eq!(outcome, SyncOutcome::Exported);
        assert_eq!(file, b"# Dal vault\n");
        assert!(moved, "the sync state did not move");
        assert!(left.is_empty(), "{left:?}");
    }
}
