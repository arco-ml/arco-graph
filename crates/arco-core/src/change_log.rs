//! Revision-ordered keys touched by native graph mutations, committed with the data.
//! Entries identify candidates only. Callers read the values at both retained cuts.
use std::collections::{BTreeMap, BTreeSet};

use arco_proto::{BranchId, PredId, RevSeq, Uid};
use fjall::{Database, OwnedWriteBatch, PersistMode, Readable, Snapshot};

use crate::storage::{EDGES, Keyspaces, META, NODES, number, revised};
use crate::{Error, GraphSnapshot, HEAD, Result, counter};

const LOG: &[u8] = b"graph_changes_v1:";
const FLOOR: &str = "graph_changes_v1_since";
pub(crate) const LOG_HEAD: &str = "graph_changes_v1_head";
const NODES_CHANGED: u8 = 0;
const EDGES_CHANGED: u8 = 1;
const FANOUT: u8 = 2;
const CHUNK_BYTES: usize = 32768;

type EdgeKey = (Uid, PredId, Uid);

#[derive(Default)]
pub(crate) struct Candidates {
    pub(crate) nodes: BTreeSet<Uid>,
    pub(crate) edges: BTreeSet<EdgeKey>,
}

// Records at or below the floor can predate the journal. This also handles a
// vault updated with an older writer and subsequently reopened with this one.
pub(crate) fn prepare(db: &Database, keys: &Keyspaces, durability: PersistMode) -> Result<()> {
    let snap = db.snapshot();
    if crate::predicate_index::aligned_head(&snap, keys, LOG_HEAD)?
        && snap.contains_key(&keys[META], FLOOR)?
    {
        return Ok(());
    }
    let head = counter::<8>(&snap, keys, HEAD)?;
    let mut batch = db.batch().durability(Some(durability));
    batch.insert(&keys[META], FLOOR, head);
    batch.insert(&keys[META], LOG_HEAD, head);
    batch.commit()?;
    Ok(())
}

fn key(branch: BranchId, kind: u8, rev: RevSeq) -> Vec<u8> {
    revised(&[LOG, &branch.to_be_bytes(), &[kind]].concat(), rev)
}

// A revision may have several chunks. Its successor sorts after all of them.
// At u64::MAX the next kind is the exclusive end of the range.
fn interval(branch: BranchId, kind: u8, start: RevSeq, end: RevSeq) -> std::ops::Range<Vec<u8>> {
    let stop = match end.checked_add(1) {
        Some(next) => key(branch, kind, next),
        None => key(branch, kind + 1, 0),
    };
    key(branch, kind, start)..stop
}

pub(crate) fn prune(
    snapshot: &Snapshot,
    batch: &mut OwnedWriteBatch,
    keys: &Keyspaces,
    branch: BranchId,
    minimum: RevSeq,
) -> Result<()> {
    for kind in [NODES_CHANGED, EDGES_CHANGED, FANOUT] {
        for item in snapshot.range(&keys[META], interval(branch, kind, 0, minimum)) {
            batch.remove(&keys[META], item.key()?);
        }
    }
    Ok(())
}

fn chunks<const N: usize>(
    batch: &mut OwnedWriteBatch,
    keys: &Keyspaces,
    revision_key: &[u8],
    entries: impl Iterator<Item = [u8; N]>,
) -> Result<()> {
    let mut entries = entries.peekable();
    let mut chunk = 0u32;
    while entries.peek().is_some() {
        let bytes: Vec<_> = entries.by_ref().take(CHUNK_BYTES / N).flatten().collect();
        let k = [revision_key, &chunk.to_be_bytes()].concat();
        batch.insert(&keys[META], k, bytes);
        chunk = chunk
            .checked_add(1)
            .ok_or(Error::Invalid("change batch too large"))?;
    }
    Ok(())
}

pub(crate) fn stage(
    batch: &mut OwnedWriteBatch,
    keys: &Keyspaces,
    branch: BranchId,
    revision: RevSeq,
    nodes: impl Iterator<Item = Uid>,
    edges: impl Iterator<Item = EdgeKey>,
) -> Result<()> {
    chunks(
        batch,
        keys,
        &key(branch, NODES_CHANGED, revision),
        nodes.map(Uid::to_be_bytes),
    )?;
    chunks(
        batch,
        keys,
        &key(branch, EDGES_CHANGED, revision),
        edges.map(|(src, pred, dst)| {
            let mut row = [0; 20];
            row[..8].copy_from_slice(&src.to_be_bytes());
            row[8..12].copy_from_slice(&pred.to_be_bytes());
            row[12..].copy_from_slice(&dst.to_be_bytes());
            row
        }),
    )
}

pub(crate) fn stage_fanout(
    batch: &mut OwnedWriteBatch,
    keys: &Keyspaces,
    branch: BranchId,
    rev: RevSeq,
    pred: PredId,
    src: Uid,
) {
    // The target set in a compact birth record is immutable, even after pruning.
    let k = key(branch, FANOUT, rev);
    batch.insert(
        &keys[META],
        k,
        [&pred.to_be_bytes()[..], &src.to_be_bytes()].concat(),
    );
}

pub(crate) fn candidates(
    left: &GraphSnapshot<'_>,
    right: &GraphSnapshot<'_>,
) -> Result<Candidates> {
    collect(left, right, true)
}

pub(crate) fn changed_nodes(
    left: &GraphSnapshot<'_>,
    right: &GraphSnapshot<'_>,
) -> Result<BTreeSet<Uid>> {
    Ok(collect(left, right, false)?.nodes)
}

fn collect(
    left: &GraphSnapshot<'_>,
    right: &GraphSnapshot<'_>,
    include_edges: bool,
) -> Result<Candidates> {
    let mut changes = Candidates::default();
    let mut cuts = BTreeMap::<BranchId, (RevSeq, RevSeq)>::new();
    for &(branch, rev) in &left.lineage {
        cuts.entry(branch).or_default().0 = rev;
    }
    for &(branch, rev) in &right.lineage {
        cuts.entry(branch).or_default().1 = rev;
    }
    for (branch, (a, b)) in cuts {
        if a != b {
            let view = if a > b { left } else { right };
            changes.read_interval(view, branch, a.min(b), a.max(b), include_edges)?;
        }
    }
    Ok(changes)
}

impl Candidates {
    fn read_interval(
        &mut self,
        view: &GraphSnapshot<'_>,
        branch: BranchId,
        lo: RevSeq,
        hi: RevSeq,
        include_edges: bool,
    ) -> Result<()> {
        let installed = RevSeq::from_be_bytes(counter(&view.inner, view.keys, FLOOR)?);
        let pruned = crate::retention::floor(&view.inner, view.keys, branch)?.unwrap_or(0);
        let floor = installed.max(pruned);
        if lo < floor {
            self.legacy_interval(view, branch, lo, hi.min(floor), include_edges)?;
        }
        let lo = lo.max(floor);
        if lo >= hi {
            return Ok(());
        }
        for entry in view.inner.range(
            &view.keys[META],
            interval(branch, NODES_CHANGED, lo + 1, hi),
        ) {
            let bytes = entry.value()?;
            let (rows, rest) = bytes.as_chunks::<8>();
            if !rest.is_empty() {
                return Err(Error::Corrupt("invalid node change journal"));
            }
            self.nodes
                .extend(rows.iter().copied().map(Uid::from_be_bytes));
        }
        if !include_edges {
            return Ok(());
        }
        for entry in view.inner.range(
            &view.keys[META],
            interval(branch, EDGES_CHANGED, lo + 1, hi),
        ) {
            let bytes = entry.value()?;
            let (rows, rest) = bytes.as_chunks::<20>();
            if !rest.is_empty() {
                return Err(Error::Corrupt("invalid edge change journal"));
            }
            for row in rows {
                self.edges.insert((
                    Uid::from_be_bytes(number(&row[..8])?),
                    PredId::from_be_bytes(number(&row[8..12])?),
                    Uid::from_be_bytes(number(&row[12..])?),
                ));
            }
        }
        for entry in view
            .inner
            .range(&view.keys[META], interval(branch, FANOUT, lo + 1, hi))
        {
            let (k, bytes) = entry.into_inner()?;
            let rev = RevSeq::from_be_bytes(number(&k[LOG.len() + 9..])?);
            let row: [u8; 12] = number(&bytes)?;
            let pred = PredId::from_be_bytes(number(&row[..4])?);
            let src = Uid::from_be_bytes(number(&row[4..])?);
            view.visit_fanout_at_birth(branch, rev, pred, src, |dst| {
                self.edges.insert((src, pred, dst));
            })?;
        }
        Ok(())
    }

    // Pre-journal history is keyed by entity first. Stream just the keys of the
    // differing branch layers, retaining only the identities within the cuts.
    fn legacy_interval(
        &mut self,
        view: &GraphSnapshot<'_>,
        branch: BranchId,
        lo: RevSeq,
        hi: RevSeq,
        include_edges: bool,
    ) -> Result<()> {
        let revisions = (lo + 1)..=hi;
        for entry in view.inner.prefix(&view.keys[NODES], branch.to_be_bytes()) {
            let k = entry.key()?;
            let k: [u8; 24] = number(&k)?;
            if revisions.contains(&RevSeq::from_be_bytes(number(&k[16..])?)) {
                self.nodes.insert(Uid::from_be_bytes(number(&k[8..16])?));
            }
        }
        if !include_edges {
            return Ok(());
        }
        for entry in view.inner.prefix(&view.keys[EDGES], branch.to_be_bytes()) {
            let k = entry.key()?;
            let k: [u8; 36] = number(&k)?;
            if revisions.contains(&RevSeq::from_be_bytes(number(&k[28..])?)) {
                self.edges.insert((
                    Uid::from_be_bytes(number(&k[12..20])?),
                    PredId::from_be_bytes(number(&k[8..12])?),
                    Uid::from_be_bytes(number(&k[20..28])?),
                ));
            }
        }
        view.visit_compact_edges(branch, revisions, |edge, _| {
            self.edges.insert(edge);
        })
    }
}

/// Rewrite every node-change row of every branch without `uids`, as if they had never changed.
pub(crate) fn scrub_nodes(
    snapshot: &Snapshot,
    batch: &mut OwnedWriteBatch,
    keys: &Keyspaces,
    uids: &BTreeSet<Uid>,
) -> Result<u64> {
    let mut rewritten = 0;
    for entry in snapshot.prefix(&keys[META], LOG) {
        let (key, value) = entry.into_inner()?;
        if key.get(LOG.len() + 8) != Some(&NODES_CHANGED) {
            continue;
        }
        let (rows, rest) = value.as_chunks::<8>();
        if !rest.is_empty() {
            return Err(Error::Corrupt("invalid node change journal"));
        }
        let kept: Vec<u8> = rows
            .iter()
            .filter(|row| !uids.contains(&Uid::from_be_bytes(**row)))
            .flatten()
            .copied()
            .collect();
        if kept.len() != value.len() {
            batch.insert(&keys[META], key.to_vec(), kept);
            rewritten += 1;
        }
    }
    Ok(rewritten)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Vault, Windowed};
    use arco_proto::{Endpoint, GraphBatch, NewEdge, NewNode};

    fn seed(vault: &Vault) -> RevSeq {
        vault
            .graph_put_batch(GraphBatch {
                nodes: (0..256)
                    .map(|_| NewNode::public("probe", b"fixture"))
                    .collect(),
                edges: vec![],
            })
            .unwrap()
            .revision
    }

    fn fanout(src: Uid, destinations: impl IntoIterator<Item = Uid>) -> GraphBatch {
        GraphBatch {
            nodes: vec![],
            edges: destinations
                .into_iter()
                .map(|dst| NewEdge {
                    source: Endpoint::Existing(src),
                    predicate: "uses".into(),
                    target: Endpoint::Existing(dst),
                    properties: Default::default(),
                })
                .collect(),
        }
    }

    #[test]
    fn prune_drops_journal_chunks_but_pinned_cuts_and_open_snapshots_still_diff() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::open(dir.path(), PersistMode::SyncAll).unwrap();
        let cut = seed(&vault);
        let before = vault.snapshot().unwrap();
        vault.pin_rev(0, cut).unwrap();
        let born = vault
            .graph_put_batch(fanout(1, (2..=256).step_by(2)))
            .unwrap();
        let concurrent_snapshot = vault.snapshot().unwrap();
        vault.remove_edge_on(0, 1, "uses", 4).unwrap();
        vault
            .prune_window(
                0,
                Windowed {
                    keep_last_revs: 1,
                    keep_duration_ms: 0,
                },
            )
            .unwrap();
        let current = vault.snapshot().unwrap();
        assert!(
            !current
                .inner
                .contains_key(&vault.keys[META], key(0, FANOUT, born.revision))
                .unwrap()
        );
        assert_eq!(before.diff(&current).unwrap().edges.added, 127);
        assert_eq!(current.diff(&concurrent_snapshot).unwrap().edges.added, 1);
        assert_eq!(
            concurrent_snapshot.diff(&before).unwrap().edges.removed,
            128
        );
        drop((before, concurrent_snapshot, current));
        drop(vault);

        let vault = Vault::open(dir.path(), PersistMode::SyncAll).unwrap();
        vault.graph_put_batch(fanout(2, [1])).unwrap();
        let pinned = vault.snapshot_on(0, Some(cut)).unwrap();
        assert_eq!(
            pinned.diff(&vault.snapshot().unwrap()).unwrap().edges.added,
            128
        );
    }

    #[test]
    fn missing_writer_watermark_restarts_coverage_after_an_unjournaled_revision() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::open(dir.path(), PersistMode::SyncAll).unwrap();
        let cut = seed(&vault);
        let first = vault.graph_put_batch(fanout(1, [2])).unwrap().revision;
        // An older writer advances the real head without producing journal rows.
        let mut batch = vault.db.batch().durability(Some(PersistMode::SyncAll));
        let snap = vault.db.snapshot();
        for row in snap.range(&vault.keys[META], interval(0, EDGES_CHANGED, first, first)) {
            batch.remove(&vault.keys[META], row.key().unwrap());
        }
        batch.insert(&vault.keys[META], LOG_HEAD, cut.to_be_bytes());
        batch.commit().unwrap();
        drop(snap);
        drop(vault);
        let vault = Vault::open(dir.path(), PersistMode::SyncAll).unwrap();
        vault.graph_put_batch(fanout(2, [3])).unwrap();
        let before = vault.snapshot_on(0, Some(cut)).unwrap();
        let after = vault.snapshot().unwrap();
        assert_eq!(before.diff(&after).unwrap().edges.added, 2);
        assert_eq!(after.diff(&before).unwrap().edges.removed, 2);
    }
}
