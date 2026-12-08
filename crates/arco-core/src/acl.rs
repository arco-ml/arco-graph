use std::collections::{BTreeSet, VecDeque};
use std::sync::{Arc, Mutex};

use arco_proto::{
    AccessRing, BranchId, BranchPolicy, BranchRecord, NodeEnvelope, ReadContext, RevSeq, ScopeId,
};
use roaring::RoaringTreemap;

use crate::{Error, GraphSnapshot, Result};

/// `open_main`: the vault lets its main branch hold documents of every scope up to this ring;
/// readers still see only the scopes and rings their context allows.
pub(crate) fn branch_accepts(
    record: &BranchRecord,
    ring: AccessRing,
    scope: ScopeId,
    open_main: Option<AccessRing>,
) -> bool {
    if record.branch_id == crate::MAIN
        && let Some(ceiling) = open_main
    {
        return ring <= ceiling.max(record.branch_ring);
    }
    ring <= record.branch_ring && (scope == 0 || record.required_scopes.contains(&scope))
}

pub(crate) fn branch_visible(record: &BranchRecord, context: &ReadContext) -> bool {
    record.branch_ring <= context.max_ring
        && record
            .required_scopes
            .iter()
            .all(|scope| context.allowed_scopes.contains(scope))
}

pub(crate) fn node_visible(node: &NodeEnvelope, context: &ReadContext) -> bool {
    node.access_ring <= context.max_ring
        && (node.scope_id == 0 || context.allowed_scopes.contains(&node.scope_id))
}

pub(crate) fn fork_policy(
    parent: &BranchRecord,
    policy: Option<BranchPolicy>,
) -> Result<BranchPolicy> {
    let mut policy = policy.unwrap_or_else(|| BranchPolicy {
        ring: parent.branch_ring,
        scopes: parent.required_scopes.clone(),
    });
    policy.scopes.retain(|scope| *scope != 0);
    policy.scopes.sort_unstable();
    policy.scopes.dedup();
    if policy.ring < parent.branch_ring
        || parent
            .required_scopes
            .iter()
            .any(|scope| policy.scopes.binary_search(scope).is_err())
    {
        return Err(Error::AclBranchViolation);
    }
    Ok(policy)
}

pub(crate) fn access_key(branch: BranchId, dimension: u8, value: u32) -> Vec<u8> {
    let mut prefix = vec![1];
    prefix.extend(branch.to_be_bytes());
    prefix.push(dimension);
    prefix.extend(value.to_be_bytes());
    prefix
}

pub(crate) const EPOCH_HEAD: &str = "acl_epochs_v1_head";
const EPOCH_PREFIX: &[u8] = b"acl_epoch_v1:";

fn epoch_prefix(branch: BranchId) -> Vec<u8> {
    [EPOCH_PREFIX, &branch.to_be_bytes()].concat()
}

pub(crate) fn stage_epoch(
    batch: &mut fjall::OwnedWriteBatch,
    keys: &crate::storage::Keyspaces,
    branch: BranchId,
    revision: RevSeq,
) {
    let prefix = epoch_prefix(branch);
    batch.insert(
        &keys[crate::storage::META],
        crate::storage::revised(&prefix, revision),
        revision.to_be_bytes(),
    );
}

const VISIBILITY_ENTRIES: usize = 8;
const MAX_CACHED_BITMAP_SIZE: usize = 512 * 1024;

struct VisibilityEntry {
    lineage: Vec<(BranchId, RevSeq)>,
    ring: AccessRing,
    scopes: Vec<ScopeId>,
    visible: Arc<Visibility>,
}

// Scope reuse to the pinned lineage and read context. Readers bypass a busy cache.
#[derive(Default)]
pub(crate) struct VisibilityCache(Mutex<VecDeque<VisibilityEntry>>);

impl VisibilityCache {
    pub(crate) fn clear(&self) {
        if let Ok(mut entries) = self.0.lock() {
            entries.clear();
        }
    }

    fn get(
        &self,
        lineage: &[(BranchId, RevSeq)],
        context: &ReadContext,
    ) -> Option<Arc<Visibility>> {
        self.0.try_lock().ok()?.iter().rev().find_map(|entry| {
            (entry.lineage == lineage
                && entry.ring == context.max_ring
                && entry.scopes == context.allowed_scopes)
                .then(|| Arc::clone(&entry.visible))
        })
    }

    fn insert(
        &self,
        lineage: &[(BranchId, RevSeq)],
        context: &ReadContext,
        visible: &Arc<Visibility>,
    ) {
        if lineage.len() > 8
            || context.allowed_scopes.len() > 32
            || visible.bitmap.serialized_size() > MAX_CACHED_BITMAP_SIZE
        {
            return;
        }
        let Ok(mut entries) = self.0.try_lock() else {
            return;
        };
        if entries.iter().any(|entry| {
            entry.lineage == lineage
                && entry.ring == context.max_ring
                && entry.scopes == context.allowed_scopes
        }) {
            return;
        }
        if entries.len() == VISIBILITY_ENTRIES {
            entries.pop_front();
        }
        entries.push_back(VisibilityEntry {
            lineage: lineage.to_vec(),
            ring: context.max_ring,
            scopes: context.allowed_scopes.clone(),
            visible: Arc::clone(visible),
        });
    }
}

pub(crate) struct Visibility {
    pub(crate) bitmap: RoaringTreemap,
    scopes_cover_rings: bool,
    max_ring: AccessRing,
}

impl GraphSnapshot<'_> {
    pub fn visible_mask(&self) -> Result<RoaringTreemap> {
        Ok(self.read_visibility()?.bitmap.clone())
    }

    pub(crate) fn read_visibility(&self) -> Result<Arc<Visibility>> {
        let context = self
            .context
            .as_ref()
            .ok_or(Error::Corrupt("read context missing"))?;
        let lineage_key = self.visibility_lineage()?;
        if let Some(visible) = self
            .visibility
            .and_then(|cache| cache.get(&lineage_key, context))
        {
            return Ok(visible);
        }
        // An admitted branch bounds the ring and scopes of every node
        // declared or merged into its monotone lineage. Legacy stores and
        // internally constructed partial views still use both ACL indexes.
        let (bitmap, scopes_cover_rings) = if self.full_branch_access {
            (self.ring_mask(context.max_ring)?, true)
        } else {
            let (rings, scopes) = self.access_bitmaps(context)?;
            let ring_total = rings.len();
            let bitmap = rings & scopes;
            let scopes_cover_rings = bitmap.len() == ring_total;
            (bitmap, scopes_cover_rings)
        };
        let visible = Arc::new(Visibility {
            scopes_cover_rings,
            bitmap,
            max_ring: context.max_ring,
        });
        if let Some(cache) = self.visibility {
            cache.insert(&lineage_key, context, &visible);
        }
        Ok(visible)
    }

    fn visibility_lineage(&self) -> Result<std::borrow::Cow<'_, [(BranchId, RevSeq)]>> {
        if !self.acl_epochs || self.visibility.is_none() {
            return Ok(std::borrow::Cow::Borrowed(&self.lineage));
        }
        let mut lineage = Vec::with_capacity(self.lineage.len());
        for &(branch, limit) in &self.lineage {
            let epoch = crate::storage::latest(
                &self.inner,
                &self.keys[crate::storage::META],
                &epoch_prefix(branch),
                limit,
            )?
            .map(|bytes| crate::number(&bytes).map(RevSeq::from_be_bytes))
            .transpose()?
            .unwrap_or(0);
            lineage.push((branch, epoch));
        }
        Ok(std::borrow::Cow::Owned(lineage))
    }

    pub(crate) fn access_mask(&self, context: &ReadContext) -> Result<RoaringTreemap> {
        let (rings, scopes) = self.access_bitmaps(context)?;
        Ok(rings & scopes)
    }

    fn access_bitmaps(&self, context: &ReadContext) -> Result<(RoaringTreemap, RoaringTreemap)> {
        let scopes = context
            .allowed_scopes
            .iter()
            .copied()
            .chain([0])
            .collect::<BTreeSet<_>>();
        let rings = self.ring_mask(context.max_ring)?;
        Ok((rings, self.access_bitmap(1, scopes)?))
    }

    pub(crate) fn ring_mask(&self, ring: AccessRing) -> Result<RoaringTreemap> {
        self.access_bitmap(0, 0..=u32::from(ring as u8))
    }

    pub(crate) fn all_nodes_visible(&self, visible: &Visibility) -> Result<bool> {
        if self.full_branch_access {
            return Ok(true);
        }
        if !visible.scopes_cover_rings {
            return Ok(false);
        }
        let higher = (u32::from(visible.max_ring as u8) + 1)..=u32::from(AccessRing::Secret as u8);
        Ok(self.access_bitmap(0, higher)?.is_empty())
    }

    fn access_bitmap(
        &self,
        dimension: u8,
        values: impl IntoIterator<Item = u32>,
    ) -> Result<RoaringTreemap> {
        let mut bitmap = RoaringTreemap::new();
        for value in values {
            let mut matching = RoaringTreemap::new();
            for &(branch, revision) in &self.lineage {
                self.replay_acl_series(
                    &access_key(branch, dimension, value),
                    revision,
                    &mut matching,
                )?;
            }
            bitmap |= matching;
        }
        Ok(bitmap)
    }
}
