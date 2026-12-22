mod delta;
#[cfg(test)]
mod delta_tests;

use std::collections::BTreeMap;
use std::time::Instant;

use arco_proto::{
    BranchId, BranchState, EdgeCitation, EdgeMeta, EdgeProperties, NodeEnvelope, PredId,
    ReadContext, RevSeq, Uid,
};
use fjall::{OwnedWriteBatch, Readable};
use roaring::RoaringTreemap;

use crate::acl::access_key;
use crate::history::branch_record;
use crate::storage::{
    ACL, BRANCHES, EDGES, FORWARD, NODES, REVERSE, node_key, posting_key, revised,
};
use crate::{
    ArchiveError, Error, GraphSnapshot, MAIN, Result, Vault, aligned, next_revision, number,
    timestamp_ms,
};

type EdgeKey = (Uid, PredId, Uid);

#[derive(Default)]
struct GraphState {
    nodes: BTreeMap<Uid, NodeEnvelope>,
    edges: BTreeMap<EdgeKey, EdgeMeta>,
}

#[derive(Default)]
struct Changes {
    nodes: BTreeMap<Uid, Option<NodeEnvelope>>,
    edges: BTreeMap<EdgeKey, Option<EdgeMeta>>,
}

#[derive(Default)]
struct BitmapDelta {
    added: RoaringTreemap,
    removed: RoaringTreemap,
}

impl Vault {
    pub fn delete_node_on(&self, branch: BranchId, uid: Uid) -> Result<RevSeq> {
        let mut turn = self.writer.lock()?;
        turn.hints.clear_branch(branch);
        let view = GraphSnapshot::open(self.db.snapshot(), &self.keys, branch, None)?;
        let mut record = branch_record(&view.inner, &self.keys, branch)?;
        if record.state != BranchState::Active {
            return Err(Error::Invalid("branch is closed"));
        }
        if view.node(uid)?.is_none() {
            return Err(Error::Invalid("unknown node"));
        }
        let changes = Changes {
            nodes: BTreeMap::from([(uid, None)]),
            edges: view
                .incident_edges(uid)?
                .into_iter()
                .map(|edge| (edge, None))
                .collect(),
        };
        record.head_rev = next_revision(&view.inner, &self.keys)?;
        let mut batch = self.db.batch().durability(Some(self.durability));
        changes.stage(
            &mut batch,
            &view,
            branch,
            record.head_rev,
            (self.predicate_index, self.posting_touches),
        )?;
        if self.acl_epochs {
            crate::acl::stage_epoch(&mut batch, &self.keys, branch, record.head_rev);
        }
        self.publish(&mut batch, &record)?;
        batch.commit()?;
        Ok(record.head_rev)
    }

    /// K7: put a retired node back, with the edges it had whose other end is still there.
    pub fn restore_node_on(&self, branch: BranchId, uid: Uid) -> Result<RevSeq> {
        self.restore_node(branch, uid, true)
    }

    /// An import brings a retired node back without its old edges: the folder says which.
    pub fn restore_bare_node_on(&self, branch: BranchId, uid: Uid) -> Result<RevSeq> {
        self.restore_node(branch, uid, false)
    }

    fn restore_node(&self, branch: BranchId, uid: Uid, with_edges: bool) -> Result<RevSeq> {
        let mut turn = self.writer.lock()?;
        turn.hints.clear_branch(branch);
        let view = GraphSnapshot::open(self.db.snapshot(), &self.keys, branch, None)?;
        let mut record = branch_record(&view.inner, &self.keys, branch)?;
        if record.state != BranchState::Active {
            return Err(Error::Invalid("branch is closed"));
        }
        let Some(mut node) = view.retired_node(uid)? else {
            return Err(Error::Invalid("the node is not retired"));
        };
        let mut edges = BTreeMap::new();
        if with_edges {
            let key = node_key(branch, uid);
            let Some(entry) = view
                .inner
                .range(
                    &self.keys[NODES],
                    key.to_vec()..=revised(&key, record.head_rev),
                )
                .next_back()
            else {
                return Err(Error::Invalid("the node was not retired on this branch"));
            };
            let retired_at = RevSeq::from_be_bytes(number(&entry.key()?[key.len()..])?);
            let before =
                GraphSnapshot::open(self.db.snapshot(), &self.keys, branch, Some(retired_at - 1))?;
            for edge in before.incident_edges(uid)? {
                let other = if edge.0 == uid { edge.2 } else { edge.0 };
                if (other == uid || view.node(other)?.is_some())
                    && let Some(meta) = before.edge_meta(edge.0, edge.1, edge.2)?
                {
                    edges.insert(edge, Some(meta));
                }
            }
        }
        node.is_deleted = false;
        node.updated_at_ms = timestamp_ms();
        let changes = Changes {
            nodes: BTreeMap::from([(uid, Some(node))]),
            edges,
        };
        record.head_rev = next_revision(&view.inner, &self.keys)?;
        let mut batch = self.db.batch().durability(Some(self.durability));
        changes.stage(
            &mut batch,
            &view,
            branch,
            record.head_rev,
            (self.predicate_index, self.posting_touches),
        )?;
        if self.acl_epochs {
            crate::acl::stage_epoch(&mut batch, &self.keys, branch, record.head_rev);
        }
        self.publish(&mut batch, &record)?;
        batch.commit()?;
        Ok(record.head_rev)
    }

    pub fn merge(&self, child: BranchId) -> Result<RevSeq> {
        if child == MAIN {
            return Err(Error::Invalid("main has no merge destination"));
        }
        let mut turn = self.writer.lock()?;
        let snapshot = self.db.snapshot();
        let mut source = branch_record(&snapshot, &self.keys, child)?;
        let parent_id = source.parent_branch;
        turn.hints.clear_branch(parent_id);
        let mut target = branch_record(&snapshot, &self.keys, parent_id)?;
        if source.state != BranchState::Active || target.state != BranchState::Active {
            return Err(Error::Invalid("merge requires active branches"));
        }

        let child_view = GraphSnapshot::open(snapshot.clone(), &self.keys, child, None)?;
        let parent_view = GraphSnapshot::open(snapshot.clone(), &self.keys, parent_id, None)?;
        let base_view =
            GraphSnapshot::open(snapshot, &self.keys, parent_id, Some(source.fork_rev))?;
        // What the destination may hold: its own policy, or every scope up to the ceiling
        // when the vault opens its main branch to all scopes.
        let destination_context = match self.main_branch_ring {
            Some(ceiling) if target.branch_id == crate::MAIN => ReadContext {
                max_ring: ceiling.max(target.branch_ring),
                allowed_scopes: self.scope_ids()?,
            },
            _ => ReadContext {
                max_ring: target.branch_ring,
                allowed_scopes: target.required_scopes.clone(),
            },
        };
        let corpus_changes = crate::corpus::merge_changes(
            &base_view,
            &parent_view,
            &child_view,
            &source,
            &target,
            &destination_context,
        )?;
        let changes = Changes::from_branch(&base_view, &parent_view, &child_view)?;
        changes.validate_merge(
            &base_view,
            &parent_view,
            &child_view,
            &target,
            self.main_branch_ring,
        )?;

        for edge in changes.edges.values().flatten() {
            if let Some(citation) = crate::evidence::CitationRecord::decode(&edge.attrs_json)?
                && !crate::evidence::citation_visible(&child_view, citation, &destination_context)?
            {
                return Err(Error::AclBranchViolation);
            }
        }

        target.head_rev = next_revision(&parent_view.inner, &self.keys)?;
        let mut batch = self.db.batch().durability(Some(self.durability));
        if self.acl_epochs && !changes.nodes.is_empty() {
            crate::acl::stage_epoch(&mut batch, &self.keys, parent_id, target.head_rev);
        }
        changes.stage(
            &mut batch,
            &parent_view,
            parent_id,
            target.head_rev,
            (self.predicate_index, self.posting_touches),
        )?;
        crate::corpus::stage_merge(&mut batch, &self.keys, corpus_changes, target.head_rev);
        crate::motif::stage_merged_motifs(
            &mut batch,
            &child_view,
            child,
            parent_id,
            target.head_rev,
        )?;
        source.state = BranchState::Merged;
        source.merged_into_rev = Some(target.head_rev);
        batch.insert(
            &self.keys[BRANCHES],
            child.to_be_bytes().to_vec(),
            rkyv::to_bytes::<ArchiveError>(&source)?.to_vec(),
        );
        self.publish(&mut batch, &target)?;
        batch.commit()?;
        Ok(target.head_rev)
    }

    /// Writes the note of an active child branch, which stays active: an import marks with it a
    /// branch it finished writing. Only the branch record changes, not its revision. Merge and
    /// discard keep the note until discard replaces it with its outcome.
    pub fn note_branch(&self, branch: BranchId, note: &str) -> Result<()> {
        if branch == MAIN || note.trim().is_empty() {
            return Err(Error::Invalid(
                "a branch note needs a child branch and text",
            ));
        }
        let _turn = self.writer.lock()?;
        let snapshot = self.db.snapshot();
        let mut record = branch_record(&snapshot, &self.keys, branch)?;
        if record.state != BranchState::Active {
            return Err(Error::Invalid("branch is closed"));
        }
        record.outcome_note = note.to_owned();
        let mut batch = self.db.batch().durability(Some(self.durability));
        batch.insert(
            &self.keys[BRANCHES],
            branch.to_be_bytes().to_vec(),
            rkyv::to_bytes::<ArchiveError>(&record)?.to_vec(),
        );
        batch.commit()?;
        Ok(())
    }

    pub fn discard(&self, branch: BranchId, outcome: &str) -> Result<RevSeq> {
        self.discard_inner(branch, outcome, None)
    }

    pub fn discard_profiled(
        &self,
        branch: BranchId,
        outcome: &str,
    ) -> Result<(RevSeq, crate::DiscardTimings)> {
        let mut timings = crate::DiscardTimings::default();
        let revision = self.discard_inner(branch, outcome, Some(&mut timings))?;
        Ok((revision, timings))
    }

    fn discard_inner(
        &self,
        branch: BranchId,
        outcome: &str,
        timings: Option<&mut crate::DiscardTimings>,
    ) -> Result<RevSeq> {
        if branch == MAIN || outcome.trim().is_empty() {
            return Err(Error::Invalid(
                "discard requires a child branch and outcome",
            ));
        }
        let waiting = timings.as_ref().map(|_| Instant::now());
        let _turn = self.writer.lock()?;
        let writer_wait = waiting.map(|start| start.elapsed());
        let snapshot = self.db.snapshot();
        let mut record = branch_record(&snapshot, &self.keys, branch)?;
        if record.state != BranchState::Active {
            return Err(Error::Invalid("branch is closed"));
        }
        record.head_rev = next_revision(&snapshot, &self.keys)?;
        record.state = BranchState::Discarded;
        record.outcome_note = outcome.to_owned();
        let mut batch = self.db.batch().durability(Some(self.durability));
        self.publish(&mut batch, &record)?;
        let committing = timings.as_ref().map(|_| Instant::now());
        batch.commit()?;
        if let Some(((timings, writer_wait), committing)) = timings.zip(writer_wait).zip(committing)
        {
            timings.writer_wait = writer_wait;
            timings.commit = committing.elapsed();
        }
        Ok(record.head_rev)
    }
}

#[derive(Default, Debug, serde::Serialize, PartialEq, Eq)]
pub struct DiffCounts {
    pub added: usize,
    pub removed: usize,
    pub changed: usize,
}

#[derive(Default, Debug, serde::Serialize, PartialEq, Eq)]
pub struct GraphDiff {
    pub nodes: DiffCounts,
    pub edges: DiffCounts,
}

fn visible_state(view: &GraphSnapshot<'_>) -> Result<GraphState> {
    let visible = view.read_visibility()?;
    let mut state = GraphState::read(view)?;
    state.nodes.retain(|uid, _| visible.bitmap.contains(*uid));
    state.edges.retain(|(source, _, target), _| {
        visible.bitmap.contains(*source) && visible.bitmap.contains(*target)
    });
    Ok(state)
}

#[derive(Debug)]
pub struct NativeEdge {
    pub source: Uid,
    pub predicate: String,
    pub target: Uid,
    pub citation: Option<EdgeCitation>,
    pub properties: EdgeProperties,
}

#[derive(Debug)]
pub struct NativeSnapshot {
    pub nodes: BTreeMap<Uid, NodeEnvelope>,
    pub edges: Vec<NativeEdge>,
    /// Stable keys of the nodes that have one (K1).
    pub keys: BTreeMap<Uid, String>,
}

impl GraphSnapshot<'_> {
    /// Refuses a lossless export when the reader cannot see every node in the branch.
    pub fn require_complete_export_view(&self) -> Result<()> {
        let all = GraphState::read(self)?;
        let visible = visible_state(self)?;
        if all.nodes.keys().any(|uid| !visible.nodes.contains_key(uid)) {
            return Err(Error::Invalid(
                "export needs a session that sees every document of the branch",
            ));
        }
        Ok(())
    }

    /// Returns the native graph in one authorized view for lossless snapshot transfer.
    pub fn native_snapshot(&self) -> Result<NativeSnapshot> {
        let state = visible_state(self)?;
        let mut edges = Vec::with_capacity(state.edges.len());
        for ((source, predicate, target), edge) in state.edges {
            let citation = crate::evidence::CitationRecord::decode(&edge.attrs_json)?;
            if let Some(citation) = citation
                && !crate::evidence::citation_visible(
                    self,
                    citation,
                    self.context
                        .as_ref()
                        .ok_or(Error::Corrupt("read context missing"))?,
                )?
            {
                continue;
            }
            let mut key = vec![1];
            key.extend(predicate.to_be_bytes());
            let bytes = self
                .inner
                .get(&self.keys[crate::storage::PRED], key)?
                .ok_or(Error::Corrupt("missing predicate name"))?;
            let predicate = String::from_utf8(bytes.to_vec())
                .map_err(|_| Error::Corrupt("invalid predicate name"))?;
            edges.push(NativeEdge {
                source,
                predicate,
                target,
                citation,
                properties: EdgeProperties {
                    status: edge.status,
                    confidence: edge.confidence,
                    weight_cost: edge.weight_cost,
                    // Provenance carries local IDs; the importer remaps it separately.
                    attrs_json: if citation.is_some() {
                        Vec::new()
                    } else {
                        edge.attrs_json
                    },
                },
            });
        }
        let mut keys = BTreeMap::new();
        for &uid in state.nodes.keys() {
            if let Some(key) = self.node_key(uid)? {
                keys.insert(uid, key);
            }
        }
        Ok(NativeSnapshot {
            nodes: state.nodes,
            edges,
            keys,
        })
    }
}

impl GraphSnapshot<'_> {
    pub fn diff(&self, later: &GraphSnapshot<'_>) -> Result<GraphDiff> {
        if !std::ptr::eq(self.keys, later.keys)
            || self
                .context
                .as_ref()
                .zip(later.context.as_ref())
                .is_none_or(|(left, right)| {
                    left.max_ring != right.max_ring || left.allowed_scopes != right.allowed_scopes
                })
        {
            return Err(Error::Invalid(
                "diff requires snapshots from the same vault and context",
            ));
        }
        delta::diff(self, later)
    }
}

impl GraphState {
    fn read(view: &GraphSnapshot<'_>) -> Result<Self> {
        let mut state = Self::default();
        for &(branch, at) in &view.lineage {
            let prefix = branch.to_be_bytes();
            for item in view.inner.prefix(&view.keys[NODES], prefix) {
                let (key, bytes) = item.into_inner()?;
                let key: [u8; 24] = number(&key)?;
                if RevSeq::from_be_bytes(number(&key[16..])?) > at {
                    continue;
                }
                let uid = Uid::from_be_bytes(number(&key[8..16])?);
                let node = rkyv::from_bytes::<NodeEnvelope, ArchiveError>(&aligned(&bytes))?;
                if node.is_deleted {
                    state.nodes.remove(&uid);
                } else {
                    state.nodes.insert(uid, node);
                }
            }
            // In this layer compact fanouts are the first write for their
            // source and predicate. Point versions below override that baseline.
            view.expand_compact_edges(branch, at, &mut state.edges)?;
            for item in view.inner.prefix(&view.keys[EDGES], prefix) {
                let (key, bytes) = item.into_inner()?;
                let key: [u8; 36] = number(&key)?;
                if RevSeq::from_be_bytes(number(&key[28..])?) > at {
                    continue;
                }
                let id = (
                    Uid::from_be_bytes(number(&key[12..20])?),
                    PredId::from_be_bytes(number(&key[8..12])?),
                    Uid::from_be_bytes(number(&key[20..28])?),
                );
                let edge = rkyv::from_bytes::<EdgeMeta, ArchiveError>(&aligned(&bytes))?;
                if edge.is_deleted {
                    state.edges.remove(&id);
                } else {
                    state.edges.insert(id, edge);
                }
            }
        }
        Ok(state)
    }
}

impl Changes {
    fn stage(
        self,
        batch: &mut OwnedWriteBatch,
        target: &GraphSnapshot<'_>,
        branch: BranchId,
        revision: RevSeq,
        indexes: (bool, bool),
    ) -> Result<()> {
        crate::change_log::stage(
            batch,
            target.keys,
            branch,
            revision,
            self.nodes.keys().copied(),
            self.edges.keys().copied(),
        )?;
        let timestamp = timestamp_ms();
        let mut access = BTreeMap::<(u8, u32), BitmapDelta>::new();
        for (uid, proposed) in self.nodes {
            let existing = target.node(uid)?;
            if let Some(before) = &existing {
                access
                    .entry((0, before.access_ring as u32))
                    .or_default()
                    .removed
                    .insert(uid);
                access
                    .entry((1, before.scope_id))
                    .or_default()
                    .removed
                    .insert(uid);
            }
            let node = if let Some(node) = proposed {
                access
                    .entry((0, node.access_ring as u32))
                    .or_default()
                    .added
                    .insert(uid);
                access
                    .entry((1, node.scope_id))
                    .or_default()
                    .added
                    .insert(uid);
                node
            } else {
                let mut tombstone = existing.ok_or(Error::Corrupt("missing node to delete"))?;
                tombstone.is_deleted = true;
                tombstone.updated_at_ms = timestamp;
                tombstone
            };
            batch.insert(
                &target.keys[NODES],
                revised(&node_key(branch, uid), revision),
                rkyv::to_bytes::<ArchiveError>(&node)?.to_vec(),
            );
        }

        for ((dimension, value), delta) in access {
            let key = access_key(branch, dimension, value);
            batch.insert(
                &target.keys[ACL],
                revised(&key, revision),
                target.acl_series_patch(&key, revision, &delta.added, &delta.removed)?,
            );
        }

        let mut postings = BTreeMap::<_, BitmapDelta>::new();
        for ((from, pred, to), proposed) in self.edges {
            let remove = proposed.is_none();
            let edge = if let Some(edge) = proposed {
                edge
            } else {
                let mut tombstone = target
                    .edge_meta(from, pred, to)?
                    .ok_or(Error::Corrupt("missing edge to delete"))?;
                tombstone.is_deleted = true;
                tombstone.updated_at_ms = timestamp;
                tombstone
            };
            for (space, node, other) in [(FORWARD, from, to), (REVERSE, to, from)] {
                let delta = postings.entry((space, pred, node)).or_default();
                if remove {
                    delta.removed.insert(other);
                } else {
                    delta.added.insert(other);
                }
            }
            let mut key = posting_key(branch, pred, from).to_vec();
            key.extend(to.to_be_bytes());
            batch.insert(
                &target.keys[EDGES],
                revised(&key, revision),
                rkyv::to_bytes::<ArchiveError>(&edge)?.to_vec(),
            );
        }
        let mut predicate_changes =
            crate::predicate_index::PredicateChanges::new(indexes.0, indexes.1);
        for ((space, predicate, uid), delta) in postings {
            if space == FORWARD {
                predicate_changes.record(target, predicate, uid, &delta.added, &delta.removed)?;
            }
            let patch =
                target.posting_patch(space, predicate, uid, &delta.added, &delta.removed)?;
            batch.insert(
                &target.keys[space],
                revised(&posting_key(branch, predicate, uid), revision),
                rkyv::to_bytes::<ArchiveError>(&patch)?.to_vec(),
            );
        }
        predicate_changes.stage(batch, target, branch, revision)
    }
}

/// Use the same versioned node and ACL postings as a merge, without replacing identity.
pub(crate) fn stage_native_revision(
    batch: &mut OwnedWriteBatch,
    target: &GraphSnapshot<'_>,
    branch: BranchId,
    revision: RevSeq,
    indexes: (bool, bool),
    uid: Uid,
    node: NodeEnvelope,
) -> Result<()> {
    Changes {
        nodes: BTreeMap::from([(uid, Some(node))]),
        edges: BTreeMap::new(),
    }
    .stage(batch, target, branch, revision, indexes)
}
