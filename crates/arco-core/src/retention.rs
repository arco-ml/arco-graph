use std::collections::BTreeSet;

use arco_proto::{ArchivedPostingPatch, BranchId, BranchRecord, Commit, EdgeMeta, RevSeq};
use fjall::{OwnedWriteBatch, Readable, Snapshot};

use crate::evidence::CitationRecord;
use crate::history::branch_record;
use crate::storage::{ACL, BRANCHES, CORPUS, EDGES, FORWARD, Keyspaces, META, NODES, REVERSE};
use crate::{ArchiveError, Error, GraphSnapshot, Result, Vault, aligned, number, timestamp_ms};

const FLOOR: &[u8] = b"retention_floor_v1:";
const PIN: &[u8] = b"retention_pin_v1:";
const CLOCK: &[u8] = b"revision_time_v1:";
const RECEIPT: &[u8] = b"arco_sourced_batch_v1:";

#[derive(Debug, Clone, Copy)]
pub struct Windowed {
    /// Number of global revision positions to retain below and including the branch head.
    pub keep_last_revs: u64,
    pub keep_duration_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PruneResult {
    pub min_available: RevSeq,
    pub removed_versions: usize,
}

fn key(prefix: &[u8], number: u64) -> Vec<u8> {
    [prefix, &number.to_be_bytes()].concat()
}

fn pin_key(branch: BranchId, revision: RevSeq) -> Vec<u8> {
    key(&key(PIN, branch), revision)
}

pub(crate) fn floor(
    snapshot: &Snapshot,
    keys: &Keyspaces,
    branch: BranchId,
) -> Result<Option<RevSeq>> {
    snapshot
        .get(&keys[META], key(FLOOR, branch))?
        .map(|raw| number(&raw).map(RevSeq::from_be_bytes))
        .transpose()
}

pub(crate) fn validate_revision(
    snapshot: &Snapshot,
    keys: &Keyspaces,
    branch: BranchId,
    requested: RevSeq,
) -> Result<()> {
    if let Some(min_available) = floor(snapshot, keys, branch)?
        && requested < min_available
        && !snapshot.contains_key(&keys[META], pin_key(branch, requested))?
    {
        return Err(Error::RevisionCompacted {
            requested,
            min_available,
        });
    }
    Ok(())
}

pub(crate) fn stage_time(batch: &mut OwnedWriteBatch, keys: &Keyspaces, revision: RevSeq) {
    batch.insert(
        &keys[META],
        key(CLOCK, revision),
        timestamp_ms().to_be_bytes().to_vec(),
    );
}

impl Vault {
    pub fn pin_rev(&self, branch: BranchId, revision: RevSeq) -> Result<()> {
        let _turn = self.writer.lock()?;
        let view = GraphSnapshot::open(self.db.snapshot(), &self.keys, branch, Some(revision))?;
        let mut batch = self.db.batch().durability(Some(self.durability));
        batch.insert(&self.keys[META], pin_key(branch, view.revision()), []);
        batch.commit()?;
        Ok(())
    }

    /// Applies an explicit maintenance window. Ordinary writes retain full history.
    pub fn prune_window(&self, branch: BranchId, window: Windowed) -> Result<PruneResult> {
        if window.keep_last_revs == 0 {
            return Err(Error::Invalid(
                "retention window must keep at least one revision",
            ));
        }
        let mut turn = self.writer.lock()?;
        turn.hints.clear_branch(branch);
        let snapshot = self.db.snapshot();
        let record = branch_record(&snapshot, &self.keys, branch)?;
        let previous = floor(&snapshot, &self.keys, branch)?.unwrap_or(record.min_queryable_rev);
        let by_count = record.head_rev.saturating_sub(window.keep_last_revs - 1);
        let by_age = time_floor(&snapshot, &self.keys, &record, window.keep_duration_ms)?;
        let minimum = by_count.min(by_age).max(previous);
        if minimum == previous {
            return Ok(PruneResult {
                min_available: minimum,
                removed_versions: 0,
            });
        }

        let mut cuts = protected_revisions(&snapshot, &self.keys, &record)?;
        let mut batch = self.db.batch().durability(Some(self.durability));
        for &revision in cuts.range(..minimum) {
            batch.insert(&self.keys[META], pin_key(branch, revision), []);
        }
        cuts.insert(minimum);
        let mut deleted = 0;
        for (space, patch) in [
            (NODES, false),
            (EDGES, false),
            (FORWARD, true),
            (REVERSE, true),
        ] {
            deleted += prune_series(
                &snapshot,
                &mut batch,
                &self.keys[space],
                &branch.to_be_bytes(),
                minimum,
                &cuts,
                patch,
            )?;
        }
        for (tag, patch) in [(1, true), (2, false), (3, true), (4, true)] {
            let prefix = key(&[tag], branch);
            deleted += prune_series(
                &snapshot,
                &mut batch,
                &self.keys[ACL],
                &prefix,
                minimum,
                &cuts,
                patch,
            )?;
        }
        for tag in [
            1,
            2,
            crate::corpus::DOCUMENT_INDEX,
            crate::projection::ACTIVE_DOCUMENT,
            crate::sequence::SEQUENCE,
            crate::sequence::SEQUENCE_ENTRY,
            crate::node_keys::NODE_KEY,
            crate::node_keys::KEY_OF_NODE,
        ] {
            deleted += prune_series(
                &snapshot,
                &mut batch,
                &self.keys[CORPUS],
                &key(&[tag], branch),
                minimum,
                &cuts,
                false,
            )?;
        }
        crate::change_log::prune(&snapshot, &mut batch, &self.keys, branch, minimum)?;
        batch.insert(
            &self.keys[META],
            key(FLOOR, branch),
            minimum.to_be_bytes().to_vec(),
        );
        batch.commit()?;
        self.active_cache.clear();
        Ok(PruneResult {
            min_available: minimum,
            removed_versions: deleted,
        })
    }
}

fn time_floor(
    snapshot: &Snapshot,
    keys: &Keyspaces,
    branch: &BranchRecord,
    duration_ms: u64,
) -> Result<RevSeq> {
    if duration_ms == 0 {
        return Ok(branch.head_rev);
    }
    let threshold = timestamp_ms().saturating_sub(i64::try_from(duration_ms).unwrap_or(i64::MAX));
    let mut first = None;
    let mut retained = branch.head_rev;
    for entry in snapshot.prefix(&keys[META], CLOCK) {
        let (key, timestamp) = entry.into_inner()?;
        let revision = RevSeq::from_be_bytes(number(&key[CLOCK.len()..])?);
        first.get_or_insert(revision);
        if (branch.min_queryable_rev..=branch.head_rev).contains(&revision)
            && i64::from_be_bytes(number(&timestamp)?) >= threshold
        {
            retained = retained.min(revision);
        }
    }
    // Legacy vaults lack timestamps for their original history.
    if first.is_none_or(|revision| revision > branch.min_queryable_rev.saturating_add(1)) {
        return Ok(branch.min_queryable_rev);
    }
    Ok(retained)
}

fn protected_revisions(
    snapshot: &Snapshot,
    keys: &Keyspaces,
    branch: &BranchRecord,
) -> Result<BTreeSet<RevSeq>> {
    let mut revisions = BTreeSet::from([branch.head_rev]);
    let prefix = key(PIN, branch.branch_id);
    for entry in snapshot.prefix(&keys[META], &prefix) {
        let pin = entry.key()?;
        revisions.insert(RevSeq::from_be_bytes(number(&pin[prefix.len()..])?));
    }
    for entry in snapshot.iter(&keys[BRANCHES]) {
        let child = rkyv::from_bytes::<BranchRecord, ArchiveError>(&aligned(&entry.value()?))?;
        if child.branch_id != branch.branch_id && child.parent_branch == branch.branch_id {
            revisions.insert(child.fork_rev);
        }
    }
    let receipt_prefix = key(RECEIPT, branch.branch_id);
    for entry in snapshot.prefix(&keys[META], &receipt_prefix) {
        let commit = rkyv::from_bytes::<Commit, ArchiveError>(&aligned(&entry.value()?))?;
        revisions.insert(commit.revision);
    }
    for entry in snapshot.iter(&keys[EDGES]) {
        let edge = rkyv::from_bytes::<EdgeMeta, ArchiveError>(&aligned(&entry.value()?))?;
        if let Some(citation) = CitationRecord::decode(&edge.attrs_json)?
            && citation.branch == branch.branch_id
        {
            revisions.insert(citation.revision);
        }
    }
    for entry in snapshot.prefix(&keys[CORPUS], [1]) {
        let document =
            rkyv::from_bytes::<crate::CorpusDocument, ArchiveError>(&aligned(&entry.value()?))?;
        if document.branch == branch.branch_id {
            revisions.insert(document.revision);
        }
    }
    Ok(revisions)
}

struct Version {
    key: fjall::UserKey,
    revision: RevSeq,
    checkpoint: bool,
}

fn prune_series(
    snapshot: &Snapshot,
    batch: &mut OwnedWriteBatch,
    space: &fjall::Keyspace,
    prefix: &[u8],
    minimum: RevSeq,
    protected: &BTreeSet<RevSeq>,
    patch: bool,
) -> Result<usize> {
    let mut group: Vec<Version> = Vec::new();
    let mut current = Vec::new();
    let mut deleted = 0;
    for entry in snapshot.prefix(space, prefix) {
        let (key, value) = entry.into_inner()?;
        let split = key
            .len()
            .checked_sub(8)
            .filter(|n| *n > prefix.len())
            .ok_or(Error::Corrupt("invalid version key"))?;
        let revision = RevSeq::from_be_bytes(number(&key[split..])?);
        if revision > minimum {
            continue;
        }
        if current != key[..split] {
            deleted += prune_group(batch, space, &group, protected, patch);
            current.clear();
            current.extend_from_slice(&key[..split]);
            group.clear();
        }
        let checkpoint = if patch {
            rkyv::access::<ArchivedPostingPatch, ArchiveError>(&aligned(&value))?
                .is_branch_checkpoint
        } else {
            false
        };
        group.push(Version {
            key,
            revision,
            checkpoint,
        });
    }
    Ok(deleted + prune_group(batch, space, &group, protected, patch))
}

fn prune_group(
    batch: &mut OwnedWriteBatch,
    space: &fjall::Keyspace,
    group: &[Version],
    protected: &BTreeSet<RevSeq>,
    patch: bool,
) -> usize {
    let mut keep = vec![false; group.len()];
    for &cut in protected {
        let end = group.partition_point(|version| version.revision <= cut);
        if end == 0 {
            continue;
        }
        let start = if patch {
            group[..end]
                .iter()
                .rposition(|version| version.checkpoint)
                .unwrap_or(0)
        } else {
            end - 1
        };
        keep[start..end].fill(true);
    }
    let mut deleted = 0;
    for (version, keep) in group.iter().zip(keep) {
        if !keep {
            batch.remove(space, version.key.clone());
            deleted += 1;
        }
    }
    deleted
}
