//! K8: a consistent copy of a vault, with a manifest of what it holds, and its restore into a new
//! folder. A backup is `<folder>/<milliseconds>/`: the database in `vault/` and `manifest.json`,
//! written last, so a folder without it is a backup that did not finish.

use std::collections::BTreeSet;
use std::path::Path;

use fjall::PersistMode;
use serde::{Deserialize, Serialize};

use crate::{Error, KeyspaceCopy, Result, Vault, VaultOptions};

const FORMAT: &str = "arco.backup/1";
const DAY_MILLIS: u64 = 86_400_000;
/// S8: the newest backup of each of the last days and weeks that have one.
const DAILY: usize = 7;
const WEEKLY: usize = 4;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupManifest {
    pub format: String,
    pub taken_unix_millis: u64,
    /// Entries, bytes and BLAKE3 of every keyspace.
    pub keyspaces: Vec<KeyspaceCopy>,
    /// Taken before an import: the retention neither removes it nor counts it.
    #[serde(default)]
    pub keep: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct BackupReport {
    /// The name of the backup inside the backups folder of the vault.
    pub id: String,
    pub entries: u64,
    /// Older backups removed by the retention.
    pub removed: Vec<String>,
}

impl Vault {
    /// Take a backup into `folder` (created if missing) while the vault keeps serving, then apply
    /// the retention to the complete backups there. A `keep` backup stays outside the retention.
    pub fn backup_into(
        &self,
        folder: &Path,
        options: &VaultOptions,
        now_unix_millis: u64,
        keep: bool,
    ) -> Result<BackupReport> {
        std::fs::create_dir_all(folder)?;
        let id = format!("{now_unix_millis:015}");
        let target = folder.join(&id);
        // Never over an existing backup.
        std::fs::create_dir(&target)?;
        let report = self.rebuild_into(&target.join("vault"), options)?;
        if !report.ok {
            return Err(Error::Invalid(
                "the backup differs from the vault: not kept",
            ));
        }
        let manifest = BackupManifest {
            format: FORMAT.into(),
            taken_unix_millis: now_unix_millis,
            keyspaces: report.keyspaces,
            keep,
        };
        let text = serde_json::to_vec_pretty(&manifest)
            .map_err(|_| Error::Invalid("the backup manifest cannot be written"))?;
        std::fs::write(target.join("manifest.tmp"), text)?;
        std::fs::rename(target.join("manifest.tmp"), target.join("manifest.json"))?;

        let mut complete = complete_backups(folder)?;
        complete.retain(|millis| !is_kept(&folder.join(format!("{millis:015}"))));
        let kept = retained(&complete);
        let mut removed = Vec::new();
        for millis in complete {
            if !kept.contains(&millis) && millis != now_unix_millis {
                let name = format!("{millis:015}");
                std::fs::remove_dir_all(folder.join(&name))?;
                removed.push(name);
            }
        }
        Ok(BackupReport {
            id,
            entries: manifest.keyspaces.iter().map(|k| k.entries).sum(),
            removed,
        })
    }
}

/// Restore the backup in `backup` into `destination`, which must not exist: the copy must have
/// the digests of the manifest and pass the storage verification.
pub fn restore_backup(
    backup: &Path,
    destination: &Path,
    durability: PersistMode,
    options: &VaultOptions,
) -> Result<BackupManifest> {
    let text = std::fs::read(backup.join("manifest.json"))?;
    let manifest: BackupManifest = serde_json::from_slice(&text)
        .map_err(|_| Error::Invalid("the backup manifest cannot be read"))?;
    if manifest.format != FORMAT || !backup.join("vault").is_dir() {
        return Err(Error::Invalid("not a backup of this format"));
    }
    let source = Vault::open_with_options(backup.join("vault"), durability, *options)?;
    let report = source.rebuild_into(destination, options)?;
    let digests = |keyspaces: &[KeyspaceCopy]| {
        keyspaces
            .iter()
            .map(|k| (k.keyspace.clone(), k.entries, k.blake3.clone()))
            .collect::<Vec<_>>()
    };
    if !report.ok || digests(&report.keyspaces) != digests(&manifest.keyspaces) {
        return Err(Error::Invalid(
            "the restored copy differs from the manifest of the backup: do not use it",
        ));
    }
    let restored = Vault::open_with_options(destination, durability, *options)?;
    if !restored.verify_storage()?.ok {
        return Err(Error::Invalid("the restored vault has damaged entries"));
    }
    restored.mark_restored()?;
    Ok(manifest)
}

fn complete_backups(folder: &Path) -> Result<Vec<u64>> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if name.len() == 15
            && name.bytes().all(|b| b.is_ascii_digit())
            && entry.path().join("manifest.json").is_file()
            && let Ok(millis) = name.parse()
        {
            found.push(millis);
        }
    }
    found.sort_unstable();
    Ok(found)
}

/// An unreadable manifest counts as kept: in doubt, nothing is removed.
fn is_kept(backup: &Path) -> bool {
    std::fs::read(backup.join("manifest.json"))
        .ok()
        .and_then(|text| serde_json::from_slice::<BackupManifest>(&text).ok())
        .is_none_or(|manifest| manifest.keep)
}

/// The newest backup of each of the last `DAILY` days and `WEEKLY` weeks (from Monday, UTC).
fn retained(sorted: &[u64]) -> BTreeSet<u64> {
    let mut kept = BTreeSet::new();
    let mut days = BTreeSet::new();
    let mut weeks = BTreeSet::new();
    for &millis in sorted.iter().rev() {
        let day = millis / DAY_MILLIS;
        // 1 January 1970 was a Thursday.
        let week = (day + 3) / 7;
        if days.len() < DAILY && days.insert(day) {
            kept.insert(millis);
        }
        if weeks.len() < WEEKLY && weeks.insert(week) {
            kept.insert(millis);
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retention_keeps_seven_days_and_four_weeks() {
        // Two backups a day for 40 days; day 4 of 1970 was a Monday.
        let all: Vec<u64> = (4..44)
            .flat_map(|d| [d * DAY_MILLIS + 1, d * DAY_MILLIS + 2])
            .collect();
        let days: Vec<u64> = retained(&all).iter().map(|m| m / DAY_MILLIS).collect();
        // The last seven days, then the last day of the three weeks before the newest one
        // that they do not already cover.
        assert_eq!(days, [24, 31, 37, 38, 39, 40, 41, 42, 43]);
        assert!(retained(&all).iter().all(|m| m % DAY_MILLIS == 2));
    }

    fn note(key: String) -> crate::DocumentWrite {
        crate::DocumentWrite::new(crate::CorpusInput {
            key: key.clone(),
            title: key.clone(),
            original: key.into_bytes(),
            ring: arco_proto::AccessRing::Public,
            scope: 0,
            segments: vec![],
            claims: vec![],
        })
    }

    #[test]
    fn a_backup_taken_during_writes_restores_with_the_same_digests() -> Result<()> {
        use std::sync::atomic::{AtomicBool, Ordering};
        let dir = tempfile::tempdir()?;
        let vault = Vault::open(dir.path().join("live"), PersistMode::Buffer)?;
        vault.transact(0, vec![note("before".into())])?;
        let stop = AtomicBool::new(false);
        let options = VaultOptions::default();
        let report = std::thread::scope(|scope| {
            let writer = scope.spawn(|| -> Result<()> {
                let mut n = 0;
                while !stop.load(Ordering::Relaxed) {
                    vault.transact(0, vec![note(format!("during/{n}"))])?;
                    n += 1;
                }
                Ok(())
            });
            let report = vault.backup_into(&dir.path().join("backups"), &options, 1_000, false);
            stop.store(true, Ordering::Relaxed);
            writer.join().expect("writer")?;
            report
        })?;
        vault.transact(0, vec![note("after".into())])?;
        let destination = dir.path().join("restored");
        restore_backup(
            &dir.path().join("backups").join(&report.id),
            &destination,
            PersistMode::Buffer,
            &options,
        )?;
        let restored = Vault::open(&destination, PersistMode::Buffer)?;
        // A restore says that what was read before is not to be kept.
        assert!(restored.purges()? > 0);
        let snapshot = restored.snapshot_on(0, None)?;
        assert!(snapshot.corpus_document("before")?.is_some());
        assert!(snapshot.corpus_document("after")?.is_none());
        Ok(())
    }
}
