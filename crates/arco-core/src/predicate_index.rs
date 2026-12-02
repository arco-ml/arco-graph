use std::collections::BTreeMap;

use arco_proto::{BranchId, PredId, RevSeq, Uid};
use fjall::{OwnedWriteBatch, Readable, Snapshot};
use roaring::RoaringTreemap;

use crate::storage::{ACL, FORWARD, Keyspaces, META, revised};
use crate::{GraphSnapshot, HEAD, Result};

pub(crate) const INDEX_HEAD: &str = "predicate_index_v1_head";
pub(crate) const TOUCH_HEAD: &str = "posting_touches_v1_head";

pub(crate) fn ready(snapshot: &Snapshot, keys: &Keyspaces) -> Result<bool> {
    aligned_head(snapshot, keys, INDEX_HEAD)
}

pub(crate) fn aligned_head(snapshot: &Snapshot, keys: &Keyspaces, name: &str) -> Result<bool> {
    let Some(index_head) = snapshot.get(&keys[META], name)? else {
        return Ok(false);
    };
    // Older binaries only advance HEAD. Falling back preserves correctness after a downgrade.
    Ok(snapshot
        .get(&keys[META], HEAD)?
        .is_some_and(|head| head == index_head))
}

#[derive(Default)]
struct SourceDelta {
    added: RoaringTreemap,
    removed: RoaringTreemap,
}

pub(crate) struct PredicateChanges {
    enabled: bool,
    by_predicate: BTreeMap<PredId, SourceDelta>,
    touched: Option<BTreeMap<PredId, RoaringTreemap>>,
}

impl PredicateChanges {
    pub(crate) fn new(enabled: bool, track_touches: bool) -> Self {
        Self {
            enabled,
            by_predicate: BTreeMap::new(),
            touched: track_touches.then(BTreeMap::new),
        }
    }

    /// Called once per changed forward posting, with the effective removals from that batch.
    pub(crate) fn record(
        &mut self,
        before: &GraphSnapshot<'_>,
        predicate: PredId,
        source: Uid,
        added: &RoaringTreemap,
        removed: &RoaringTreemap,
    ) -> Result<()> {
        if let Some(touched) = &mut self.touched {
            touched.entry(predicate).or_default().insert(source);
        }
        if !self.enabled {
            return Ok(());
        }
        if !added.is_empty() {
            self.by_predicate
                .entry(predicate)
                .or_default()
                .added
                .insert(source);
        } else if !removed.is_empty() {
            let outgoing = before.adjacency(FORWARD, predicate, source, &before.lineage)?;
            if outgoing.is_subset(removed) {
                self.by_predicate
                    .entry(predicate)
                    .or_default()
                    .removed
                    .insert(source);
            }
        }
        Ok(())
    }

    pub(crate) fn stage(
        self,
        batch: &mut OwnedWriteBatch,
        base: &GraphSnapshot<'_>,
        branch: BranchId,
        revision: RevSeq,
    ) -> Result<()> {
        for (predicate, delta) in self.by_predicate {
            let prefix = bitmap_key(3, branch, predicate);
            batch.insert(
                &base.keys[ACL],
                revised(&prefix, revision),
                base.acl_series_patch(&prefix, revision, &delta.added, &delta.removed)?,
            );
        }
        if let Some(touched) = self.touched {
            let empty = RoaringTreemap::new();
            for (predicate, sources) in touched {
                let prefix = bitmap_key(4, branch, predicate);
                batch.insert(
                    &base.keys[ACL],
                    revised(&prefix, revision),
                    base.acl_series_patch(&prefix, revision, &sources, &empty)?,
                );
            }
        }
        Ok(())
    }
}

pub(crate) fn bitmap_key(tag: u8, branch: BranchId, predicate: PredId) -> Vec<u8> {
    let mut key = Vec::with_capacity(13);
    key.push(tag);
    key.extend(branch.to_be_bytes());
    key.extend(predicate.to_be_bytes());
    key
}

pub(crate) struct PostingLayer {
    pub(crate) branch: BranchId,
    pub(crate) revision: RevSeq,
    pub(crate) sources: RoaringTreemap,
    pub(crate) materialized: Option<RevSeq>,
}

impl GraphSnapshot<'_> {
    pub(crate) fn forward_posting_layers(
        &self,
        predicate: PredId,
    ) -> Result<Option<Vec<PostingLayer>>> {
        if !aligned_head(&self.inner, self.keys, TOUCH_HEAD)? {
            return Ok(None);
        }
        let mut layers = Vec::with_capacity(self.lineage.len());
        for &(branch, revision) in &self.lineage {
            let materialized =
                crate::forward_read::matching_epoch(self, branch, predicate, revision)?;
            let sources = if branch == crate::MAIN
                && let Some(epoch) = materialized
                && ready(&self.inner, self.keys)?
            {
                self.forward_summary(branch, predicate, epoch)?
                    .added
                    .clone()
            } else {
                let mut sources = RoaringTreemap::new();
                self.replay_acl_series(&bitmap_key(4, branch, predicate), revision, &mut sources)?;
                sources
            };
            if !sources.is_empty() {
                layers.push(PostingLayer {
                    branch,
                    revision,
                    sources,
                    materialized,
                });
            }
        }
        Ok(Some(layers))
    }

    pub(crate) fn indexed_predicate_sources(&self, predicate: PredId) -> Result<RoaringTreemap> {
        let mut sources = RoaringTreemap::new();
        for &(branch, revision) in &self.lineage {
            if let Some(epoch) =
                crate::forward_read::matching_epoch(self, branch, predicate, revision)?
            {
                self.apply_forward_checkpoint(branch, predicate, 0, epoch, &mut sources)?;
            } else {
                self.replay_acl_series(&bitmap_key(3, branch, predicate), revision, &mut sources)?;
            }
        }
        Ok(sources)
    }
}

#[cfg(test)]
mod tests {
    use super::INDEX_HEAD;
    use crate::{GraphSnapshot, META, PersistMode, Vault};
    use arco_proto::{
        AccessRing, BranchPolicy, Endpoint, GraphBatch, NewEdge, NewNode, Pattern, ReadContext,
    };
    use fjall::Readable;

    #[test]
    fn partial_visibility_and_stale_indexes_keep_exact_endpoint_filtering() {
        let dir = tempfile::tempdir().unwrap();
        let pattern = Pattern::Predicate("c".into());
        {
            let vault = Vault::open(dir.path(), PersistMode::SyncAll).unwrap();
            let branch = vault
                .fork_with_policy(
                    0,
                    "mixed",
                    "scope-restricted target",
                    Some(BranchPolicy {
                        ring: AccessRing::Operational,
                        scopes: vec![2],
                    }),
                )
                .unwrap()
                .branch_id;
            let mut hidden = NewNode::public("note", vec![]);
            hidden.scope_id = 2;
            let commit = vault
                .graph_put_batch_on(
                    branch,
                    GraphBatch {
                        nodes: vec![NewNode::public("note", vec![]), hidden],
                        edges: vec![NewEdge {
                            properties: Default::default(),
                            source: Endpoint::New(0),
                            predicate: "c".into(),
                            target: Endpoint::New(1),
                        }],
                    },
                )
                .unwrap();
            let complete = ReadContext {
                max_ring: AccessRing::Operational,
                allowed_scopes: vec![2],
            };
            let public = vault.snapshot_for(branch, None, &complete).unwrap();
            assert_eq!(
                public.pattern_intersect(&pattern).unwrap().min(),
                Some(commit.nodes[0])
            );
            let mut partial =
                GraphSnapshot::open(vault.db.snapshot(), &vault.keys, branch, None).unwrap();
            partial.context = Some(ReadContext::default());
            partial.visibility = Some(&vault.visibility);
            assert!(partial.node(commit.nodes[0]).unwrap().is_some());
            assert!(partial.pattern_intersect(&pattern).unwrap().is_empty());

            // Emulate an older writer's HEAD advancing without maintaining the new watermark.
            vault.keys[META]
                .insert(INDEX_HEAD, (commit.revision - 1).to_be_bytes().to_vec())
                .unwrap();
            let stale = vault.snapshot_for(branch, None, &complete).unwrap();
            assert_eq!(
                stale.pattern_intersect(&pattern).unwrap().min(),
                Some(commit.nodes[0])
            );
        }
        let vault = Vault::open(dir.path(), PersistMode::SyncAll).unwrap();
        assert!(!vault.predicate_index);
        vault
            .graph_put_batch(GraphBatch {
                nodes: vec![NewNode::public("note", vec![])],
                edges: vec![],
            })
            .unwrap();
        let view = vault.db.snapshot();
        assert_ne!(
            view.get(&vault.keys[META], crate::HEAD).unwrap(),
            view.get(&vault.keys[META], INDEX_HEAD).unwrap()
        );
    }
}
