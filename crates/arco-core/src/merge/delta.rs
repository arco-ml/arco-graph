use std::collections::{BTreeMap, BTreeSet};

use arco_proto::{BranchId, BranchRecord, EdgeMeta, PredId, RevSeq, Uid};
use fjall::Readable;
use roaring::RoaringTreemap;

use super::{Changes, DiffCounts, EdgeKey, GraphDiff};
use crate::acl::branch_accepts;
use crate::change_log::{candidates, changed_nodes};
use crate::storage::{FORWARD, PRED, REVERSE, posting_key, revised};
use crate::{Error, GraphSnapshot, Result, number};

impl GraphSnapshot<'_> {
    /// Use native postings, including compact fanouts and inherited point
    /// overrides. Projected document relations have their own source lifecycle.
    pub(super) fn incident_edges(&self, uid: Uid) -> Result<BTreeSet<EdgeKey>> {
        let mut edges = BTreeSet::new();
        for entry in self.inner.prefix(&self.keys[PRED], [1]) {
            let key = entry.key()?;
            let pred = PredId::from_be_bytes(number(&key[1..])?);
            for target in self.adjacency(FORWARD, pred, uid, &self.lineage)? {
                edges.insert((uid, pred, target));
            }
            for source in self.adjacency(REVERSE, pred, uid, &self.lineage)? {
                edges.insert((source, pred, uid));
            }
        }
        Ok(edges)
    }
}

/// Every native edge mutation also versions its forward posting, including a
/// compact birth, a tombstone or a metadata-only write. After several point
/// lookups for the same posting we can discard provably untouched layers at
/// this snapshot's cut without decoding the adjacency of a high-degree hub.
struct EdgeReader<'s, 'db> {
    view: &'s GraphSnapshot<'db>,
    group: Option<(Uid, PredId)>,
    probes: usize,
    layers: Vec<(BranchId, RevSeq)>,
}

impl<'s, 'db> EdgeReader<'s, 'db> {
    fn new(view: &'s GraphSnapshot<'db>) -> Self {
        Self {
            view,
            group: None,
            probes: 0,
            layers: Vec::new(),
        }
    }

    fn read(&mut self, (source, pred, target): EdgeKey) -> Result<Option<EdgeMeta>> {
        const FILTER_AT: usize = 8;
        if self.group != Some((source, pred)) {
            self.group = Some((source, pred));
            self.probes = 0;
        }
        self.probes += 1;
        if self.probes < FILTER_AT {
            return self.view.edge_meta(source, pred, target);
        }
        if self.probes == FILTER_AT {
            self.layers.clear();
            for &(branch, rev) in &self.view.lineage {
                let key = posting_key(branch, pred, source);
                if self
                    .view
                    .inner
                    .range(&self.view.keys[FORWARD], key.to_vec()..=revised(&key, rev))
                    .next()
                    .map(|row| row.key())
                    .transpose()?
                    .is_some()
                {
                    self.layers.push((branch, rev));
                }
            }
        }
        self.view.edge_meta_in(source, pred, target, &self.layers)
    }
}

/// Keep precisely the proposals that differ from both the fork and the
/// destination. Comparing complete values also detects metadata-only conflicts.
fn three_way<K: Copy + Ord, V: PartialEq>(
    keys: BTreeSet<K>,
    parent_advanced: bool,
    mut base: impl FnMut(K) -> Result<Option<V>>,
    mut parent: impl FnMut(K) -> Result<Option<V>>,
    mut child: impl FnMut(K) -> Result<Option<V>>,
    conflict: &'static str,
) -> Result<BTreeMap<K, Option<V>>> {
    let mut changes = BTreeMap::new();
    for key in keys {
        let before = base(key)?;
        let proposed = child(key)?;
        if proposed == before {
            continue;
        }
        if parent_advanced {
            let current = parent(key)?;
            if current == proposed {
                continue;
            }
            if current != before {
                return Err(Error::MergeConflict(conflict));
            }
        }
        changes.insert(key, proposed);
    }
    Ok(changes)
}

impl Changes {
    pub(super) fn from_branch(
        base: &GraphSnapshot<'_>,
        parent: &GraphSnapshot<'_>,
        child: &GraphSnapshot<'_>,
    ) -> Result<Self> {
        let touched = candidates(base, child)?;
        let parent_advanced = base.lineage != parent.lineage;
        let mut base_edges = EdgeReader::new(base);
        let mut parent_edges = EdgeReader::new(parent);
        let mut child_edges = EdgeReader::new(child);
        Ok(Self {
            nodes: three_way(
                touched.nodes,
                parent_advanced,
                |uid| base.node(uid),
                |uid| parent.node(uid),
                |uid| child.node(uid),
                "divergent node updates",
            )?,
            edges: three_way(
                touched.edges,
                parent_advanced,
                |key| base_edges.read(key),
                |key| parent_edges.read(key),
                |key| child_edges.read(key),
                "divergent edge updates",
            )?,
        })
    }

    pub(super) fn validate_merge(
        &self,
        base: &GraphSnapshot<'_>,
        parent: &GraphSnapshot<'_>,
        child: &GraphSnapshot<'_>,
        destination: &BranchRecord,
    ) -> Result<()> {
        for node in self.nodes.values().flatten() {
            if !branch_accepts(destination, node.access_ring, node.scope_id) {
                return Err(Error::AclBranchViolation);
            }
        }

        // Every existing parent edge already had two endpoints. Only a
        // proposed edge or a node deletion can invalidate that invariant.
        let mut endpoints = BTreeSet::new();
        for (&(source, _, target), _) in self.edges.iter().filter(|(_, edge)| edge.is_some()) {
            endpoints.extend([source, target]);
        }
        for uid in endpoints {
            let stored;
            let resulting = match self.nodes.get(&uid) {
                Some(change) => change.as_ref(),
                None => {
                    stored = parent.node(uid)?;
                    stored.as_ref()
                }
            };
            let node = resulting.ok_or(Error::MergeConflict("edge endpoint was deleted"))?;
            if !branch_accepts(destination, node.access_ring, node.scope_id) {
                return Err(Error::AclBranchViolation);
            }
        }

        if parent.lineage == base.lineage {
            return Ok(());
        }
        let projected = child.has_projected_supports()?;
        for (&uid, _) in self.nodes.iter().filter(|(_, node)| node.is_none()) {
            if parent
                .incident_edges(uid)?
                .iter()
                .any(|edge| !matches!(self.edges.get(edge), Some(None)))
            {
                return Err(Error::MergeConflict("edge endpoint was deleted"));
            }
            if projected && parent.added_incident_support(base, uid)? {
                return Err(Error::MergeConflict(
                    "deleted endpoint has a new document relation",
                ));
            }
        }
        if projected {
            for uid in changed_nodes(base, parent)? {
                if parent.node(uid)?.is_none()
                    && base.node(uid)?.is_some()
                    && child.added_incident_support(base, uid)?
                {
                    return Err(Error::MergeConflict(
                        "document relation references a deleted endpoint",
                    ));
                }
            }
        }
        Ok(())
    }
}

impl DiffCounts {
    fn observe<V: PartialEq>(&mut self, before: Option<V>, after: Option<V>) {
        match (before, after) {
            (None, Some(_)) => self.added += 1,
            (Some(_), None) => self.removed += 1,
            (Some(a), Some(b)) if a != b => self.changed += 1,
            _ => {}
        }
    }
}

fn visible_edge(
    reader: &mut EdgeReader<'_, '_>,
    visible: &RoaringTreemap,
    (source, pred, target): EdgeKey,
) -> Result<Option<EdgeMeta>> {
    if visible.contains(source) && visible.contains(target) {
        reader.read((source, pred, target))
    } else {
        Ok(None)
    }
}

pub(super) fn diff(before: &GraphSnapshot<'_>, after: &GraphSnapshot<'_>) -> Result<GraphDiff> {
    let mut touched = candidates(before, after)?;
    let mut diff = GraphDiff::default();
    if touched.nodes.is_empty() && touched.edges.is_empty() {
        return Ok(diff);
    }
    let old = before.read_visibility()?;
    let new = after.read_visibility()?;
    for uid in touched.nodes {
        let earlier = before.stored_node(uid)?;
        let later = after.stored_node(uid)?;
        let was_visible = old.bitmap.contains(uid);
        let is_visible = new.bitmap.contains(uid);
        // Birth and deletion already journal all native edges they add/remove.
        // An ACL change on a surviving node can also reveal unchanged edges.
        if was_visible != is_visible && earlier.is_some() && later.is_some() {
            let visible_side = if was_visible { before } else { after };
            touched.edges.extend(visible_side.incident_edges(uid)?);
        }
        diff.nodes.observe(
            earlier.filter(|_| was_visible),
            later.filter(|_| is_visible),
        );
    }
    let mut before_edges = EdgeReader::new(before);
    let mut after_edges = EdgeReader::new(after);
    for key in touched.edges {
        diff.edges.observe(
            visible_edge(&mut before_edges, &old.bitmap, key)?,
            visible_edge(&mut after_edges, &new.bitmap, key)?,
        );
    }
    Ok(diff)
}
