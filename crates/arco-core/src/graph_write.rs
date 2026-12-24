//! The write path of the native graph: batches of nodes and edges, node metadata updates and
//! edge removal, staged and committed through the vault's single writer.
//!
//! Over 600 lines because of `apply_graph`, one function of about 380 lines that stages a
//! whole batch; dividing it is a change of code, not of place, and is left for later
//! (docs/architettura.md, section 5).
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use arco_proto::{
    BranchId, BranchRecord, BranchState, Commit, EdgeMeta, Endpoint, EpistemicStatus, GraphBatch,
    NewEdge, NodeEnvelope, PredId, RawBlobRecord, ReadContext, RevSeq, Uid,
};
use fjall::Readable;
use rkyv::rancor::Error as ArchiveError;
use roaring::RoaringTreemap;

use crate::storage::{
    ACL, BLOBS, EDGES, FORWARD, META, NODES, PACKED, PRED, REVERSE, TEXT, node_key, posting_key,
    revised,
};
use crate::{
    Error, GraphSnapshot, MAIN, NEXT_PRED, NEXT_UID, Result, Vault, acl, change_log,
    compact_fanout, counter, evidence, history, next_revision, predicate_index, predicate_key,
    storage, text, timestamp_ms, validate_edge_properties,
};

/// Time spent in each phase of a successful graph batch.
#[derive(Debug, Default)]
pub struct BatchTimings {
    pub writer_wait: Duration,
    pub prepare: Duration,
    pub postings: Duration,
    pub commit: Duration,
}

#[derive(Default)]
pub(crate) struct GraphWrite<'a> {
    remove: bool,
    source: Option<evidence::Sourcing>,
    profile: Option<(&'a mut BatchTimings, Instant, Instant)>,
    hints: Option<&'a mut history::DenseHints>,
}

impl Vault {
    pub fn graph_put_batch(&self, input: GraphBatch) -> Result<Commit> {
        self.graph_put_batch_on(MAIN, input)
    }

    pub fn graph_put_batch_on(&self, branch: BranchId, input: GraphBatch) -> Result<Commit> {
        self.apply_edges(branch, input, false, None, None)
            .map(|(commit, _)| commit)
    }

    /// Updates the epistemic envelope on an active branch, keeping UID and blob identity stable.
    pub fn update_node_cognition(
        &self,
        branch: BranchId,
        uid: Uid,
        status: Option<EpistemicStatus>,
        horizon: Option<u8>,
        context: &ReadContext,
    ) -> Result<RevSeq> {
        if status.is_none() && horizon.is_none() {
            return Err(Error::Invalid("node update requires status or horizon"));
        }
        let _turn = self.writer.lock()?;
        let view = self.snapshot_for(branch, None, context)?;
        let mut record = history::branch_record(&view.inner, &self.keys, branch)?;
        if record.state != BranchState::Active {
            return Err(Error::Invalid("branch is closed"));
        }
        let mut node = view.node(uid)?.ok_or(Error::Invalid("unknown node"))?;
        if !acl::branch_accepts(
            &record,
            node.access_ring,
            node.scope_id,
            self.main_branch_ring,
        ) {
            return Err(Error::AclBranchViolation);
        }
        let status = status.unwrap_or(node.status);
        let horizon = horizon.unwrap_or(node.horizon);
        if (node.status, node.horizon) == (status, horizon) {
            return Ok(record.head_rev);
        }
        node.status = status;
        node.horizon = horizon;
        node.updated_at_ms = timestamp_ms();
        record.head_rev = next_revision(&view.inner, &self.keys)?;
        let mut batch = self.db.batch().durability(Some(self.durability));
        batch.insert(
            &self.keys[NODES],
            revised(&node_key(branch, uid), record.head_rev),
            rkyv::to_bytes::<ArchiveError>(&node)?.to_vec(),
        );
        change_log::stage(
            &mut batch,
            &self.keys,
            branch,
            record.head_rev,
            std::iter::once(uid),
            std::iter::empty(),
        )?;
        self.publish(&mut batch, &record)?;
        batch.commit()?;
        Ok(record.head_rev)
    }

    pub fn graph_put_batch_profiled_on(
        &self,
        branch: BranchId,
        input: GraphBatch,
    ) -> Result<(Commit, BatchTimings)> {
        let mut timings = BatchTimings::default();
        let (commit, _) = self.apply_edges(branch, input, false, Some(&mut timings), None)?;
        Ok((commit, timings))
    }

    pub fn remove_edge_on(
        &self,
        branch: BranchId,
        source: Uid,
        predicate: &str,
        target: Uid,
    ) -> Result<RevSeq> {
        let edge = NewEdge {
            properties: Default::default(),
            source: Endpoint::Existing(source),
            predicate: predicate.to_owned(),
            target: Endpoint::Existing(target),
        };
        let (commit, _) = self.apply_edges(
            branch,
            GraphBatch {
                nodes: vec![],
                edges: vec![edge],
            },
            true,
            None,
            None,
        )?;
        Ok(commit.revision)
    }

    pub(crate) fn stage_predicate(
        &self,
        batch: &mut fjall::OwnedWriteBatch,
        label: &str,
        id: PredId,
    ) {
        batch.insert(&self.keys[PRED], predicate_key(label), id.to_be_bytes());
        let mut key = vec![1];
        key.extend(id.to_be_bytes());
        batch.insert(&self.keys[PRED], key, label.as_bytes());
    }

    pub(crate) fn writable_endpoints(
        &self,
        base: &GraphSnapshot<'_>,
        record: &BranchRecord,
    ) -> Result<RoaringTreemap> {
        if self.posting_touches {
            base.ring_mask(record.branch_ring)
        } else {
            base.access_mask(&ReadContext {
                max_ring: record.branch_ring,
                allowed_scopes: record.required_scopes.clone(),
            })
        }
    }

    pub(crate) fn apply_edges(
        &self,
        branch: BranchId,
        input: GraphBatch,
        remove: bool,
        mut timings: Option<&mut BatchTimings>,
        sourcing: Option<evidence::Sourcing>,
    ) -> Result<(Commit, bool)> {
        let start = timings.as_ref().map(|_| Instant::now());
        let mut fanout = if !remove && sourcing.is_none() {
            compact_fanout::PreparedFanout::from_batch(&input)
        } else {
            None
        };
        if let Some(prepared) = &mut fanout {
            prepared.precheck_endpoints(self, branch);
        }
        let waiting = start.map(|_| Instant::now());
        let mut turn = self.writer.lock()?;
        let acquired = waiting.map(|_| Instant::now());
        let mut base = GraphSnapshot::open(self.db.snapshot(), &self.keys, branch, None)?;
        base.series = Some(&self.series);
        if let Some(fanout) = fanout
            && let Some(commit) =
                self.try_compact_fanout(&base, &fanout, timings.as_deref_mut().zip(acquired))?
        {
            drop(turn);
            // The input owns a predicate string per edge. Freeing the caller's
            // allocations is not part of publication and can run alongside the next writer.
            drop(input);
            if let (Some(t), Some(start), Some(waiting), Some(acquired)) =
                (timings, start, waiting, acquired)
            {
                t.writer_wait = acquired - waiting;
                t.prepare += waiting - start;
            }
            return Ok((commit, true));
        }
        let result = self.apply_graph(
            base,
            input,
            GraphWrite {
                remove,
                source: sourcing,
                hints: Some(&mut turn.hints),
                profile: timings
                    .as_deref_mut()
                    .zip(waiting)
                    .zip(acquired)
                    .map(|((stats, waiting), acquired)| (stats, waiting, acquired)),
            },
            |_, _| Ok(crate::fields::ActiveChange::default()),
        );
        if result.is_err() {
            turn.hints.clear();
        }
        if let (Some(t), Some(start), Some(waiting)) = (timings, start, waiting) {
            t.prepare += waiting - start;
        }
        result
    }

    pub(crate) fn apply_graph(
        &self,
        base: GraphSnapshot<'_>,
        input: GraphBatch,
        options: GraphWrite<'_>,
        stage: impl FnOnce(&mut fjall::OwnedWriteBatch, &Commit) -> Result<crate::fields::ActiveChange>,
    ) -> Result<(Commit, bool)> {
        let GraphWrite {
            remove,
            source: sourcing,
            profile,
            mut hints,
        } = options;
        let branch = base.branch_id();
        let mut record = history::branch_record(&base.inner, &self.keys, branch)?;
        if record.state != BranchState::Active {
            return Err(Error::Invalid("branch is closed"));
        }
        if input.nodes.is_empty() && input.edges.is_empty() {
            return Err(Error::Invalid("empty graph batch"));
        }

        if let Some(sourcing) = &sourcing {
            if let Some(commit) = sourcing.previous_commit(&base)? {
                return Ok((commit, false));
            }
            sourcing.validate(&base, &record, self.main_branch_ring)?;
        }

        crate::node_keys::check_new(
            &base,
            input.nodes.iter().filter_map(|node| node.key.as_deref()),
            self.ring_ceiling.is_some(),
        )?;
        let revision = next_revision(&base.inner, &self.keys)?;
        let mut next_uid = u64::from_be_bytes(counter(&base.inner, &self.keys, NEXT_UID)?);
        let first_new_pred = u32::from_be_bytes(counter(&base.inner, &self.keys, NEXT_PRED)?);
        let mut next_pred = first_new_pred;
        let capacity = input
            .nodes
            .len()
            .saturating_mul(3)
            .saturating_add(input.edges.len().saturating_mul(3))
            .saturating_add(12);
        let mut batch = fjall::OwnedWriteBatch::with_capacity(self.db.clone(), capacity)
            .durability(Some(self.durability));
        let mut nodes = Vec::with_capacity(input.nodes.len());
        let mut blobs = BTreeSet::new();
        let mut normalized = BTreeSet::new();
        let timestamp = timestamp_ms();
        let mut access_postings = BTreeMap::<_, RoaringTreemap>::new();

        for node in input.nodes {
            if node.kind.trim().is_empty() {
                return Err(Error::Invalid("node kind is empty"));
            }
            self.zone_accepts(node.access_ring)?;
            if !acl::branch_accepts(
                &record,
                node.access_ring,
                node.scope_id,
                self.main_branch_ring,
            ) {
                return Err(Error::AclBranchViolation);
            }
            let uid = next_uid;
            next_uid = next_uid.checked_add(1).ok_or(Error::Exhausted(NEXT_UID))?;
            if let Some(key) = &node.key {
                crate::node_keys::stage(
                    &mut batch,
                    &self.keys,
                    branch,
                    revision,
                    uid,
                    key,
                    self.ring_ceiling.is_some(),
                );
            }
            let kind = text::canonical_label(&node.kind);
            let indexed = self
                .native_text_max_bytes
                .is_none_or(|limit| node.original.len() <= limit);
            let text_record = if indexed {
                text::normalized(&kind, &node.original)
            } else {
                None
            };
            let norm_text_id = if let Some((id, record)) = text_record {
                if normalized.insert(id) && !base.inner.contains_key(&self.keys[TEXT], id)? {
                    batch.insert(
                        &self.keys[TEXT],
                        id.to_vec(),
                        rkyv::to_bytes::<ArchiveError>(&record)?.to_vec(),
                    );
                }
                Some(id)
            } else {
                None
            };
            let hash = *blake3::hash(&node.original).as_bytes();
            if blobs.insert(hash)
                && !base.inner.contains_key(&self.keys[BLOBS], hash)?
                && !base.inner.contains_key(&self.keys[PACKED], hash)?
            {
                let record = RawBlobRecord {
                    raw_blake3: hash,
                    original_len: node.original.len() as u64,
                    media_hint: String::new(),
                    raw_bytes: node.original,
                };
                batch.insert(
                    &self.keys[BLOBS],
                    hash.to_vec(),
                    rkyv::to_bytes::<ArchiveError>(&record)?.to_vec(),
                );
            }
            let envelope = NodeEnvelope {
                raw_blob_id: hash,
                norm_text_id,
                kind,
                horizon: node.horizon,
                status: node.status,
                access_ring: node.access_ring,
                scope_id: node.scope_id,
                updated_at_ms: timestamp,
                is_deleted: false,
            };
            batch.insert(
                &self.keys[NODES],
                revised(&node_key(branch, uid), revision),
                rkyv::to_bytes::<ArchiveError>(&envelope)?.to_vec(),
            );
            access_postings
                .entry((0, u32::from(node.access_ring as u8)))
                .or_default()
                .insert(uid);
            access_postings
                .entry((1, node.scope_id))
                .or_default()
                .insert(uid);
            nodes.push(uid);
        }

        let existing = if input.edges.iter().any(|edge| {
            matches!(edge.source, Endpoint::Existing(_))
                || matches!(edge.target, Endpoint::Existing(_))
        }) {
            self.writable_endpoints(&base, &record)?
        } else {
            RoaringTreemap::new()
        };
        let mut predicates = BTreeMap::new();
        let mut canonical_predicates = BTreeMap::new();
        let mut forward = BTreeMap::<_, RoaringTreemap>::new();
        // Fan-out to an ordered set shares one reverse bitmap.
        let fanout = input
            .edges
            .first()
            .filter(|first| {
                input.edges.len() >= 128
                    && input.edges.windows(2).all(|pair| {
                        matches!(
                            (pair[0].target, pair[1].target),
                            (Endpoint::Existing(a), Endpoint::Existing(b)) if a < b
                        )
                    })
                    && input.edges.iter().all(|edge| {
                        edge.source == first.source && edge.predicate == first.predicate
                    })
            })
            .map(|first| resolve_endpoint(&existing, &nodes, first.source))
            .transpose()?
            .map(|uid| RoaringTreemap::from_iter([uid]));
        let mut ordered_reverse = Vec::new();
        let mut reverse = BTreeMap::<_, RoaringTreemap>::new();
        let meta = EdgeMeta {
            status: EpistemicStatus::Extracted,
            weight_cost: 0.0,
            confidence: 100,
            attrs_json: Vec::new(),
            updated_at_ms: timestamp,
            is_deleted: remove,
        };
        let encoded_meta = fjall::UserValue::from(rkyv::to_bytes::<ArchiveError>(&meta)?.to_vec());
        let default_properties = arco_proto::EdgeProperties::default();
        let mut custom_edges = BTreeSet::new();
        let mut preserved_approvals = Vec::new();
        let mut previous_edges = history::EdgeReader::new(&base);
        for (index, edge) in input.edges.into_iter().enumerate() {
            let mut properties = edge.properties;
            let custom = properties != default_properties;
            if custom {
                validate_edge_properties(&properties, sourcing.is_some())?;
            }
            let predicate = if let Some(id) = predicates.get(&edge.predicate).copied() {
                id
            } else {
                let label = text::canonical_label(&edge.predicate);
                if label.trim().is_empty() || label.len() >= u16::MAX as usize {
                    return Err(Error::Invalid("invalid predicate length"));
                }
                let id = if let Some(id) = canonical_predicates.get(&label).copied() {
                    id
                } else {
                    let id = if let Some(id) = base.canonical_predicate_id(&label)? {
                        id
                    } else {
                        let id = next_pred;
                        next_pred = next_pred
                            .checked_add(1)
                            .ok_or(Error::Exhausted(NEXT_PRED))?;
                        self.stage_predicate(&mut batch, &label, id);
                        id
                    };
                    canonical_predicates.insert(label, id);
                    id
                };
                predicates.insert(edge.predicate, id);
                id
            };
            let from = resolve_endpoint(&existing, &nodes, edge.source)?;
            let to = resolve_endpoint(&existing, &nodes, edge.target)?;
            if remove
                && !base
                    .adjacency(FORWARD, predicate, from, &base.lineage)?
                    .contains(to)
            {
                return Err(Error::Invalid("edge is not present"));
            }
            if !forward.entry((predicate, from)).or_default().insert(to) {
                if sourcing.is_some() || custom || custom_edges.contains(&(from, predicate, to)) {
                    return Err(Error::Invalid("duplicate edge with metadata"));
                }
                continue;
            }
            if custom {
                custom_edges.insert((from, predicate, to));
            }
            let citation = sourcing
                .as_ref()
                .map(|s| s.citation_at(index, base.revision()));
            if !remove
                && predicate < first_new_pred
                && matches!(
                    (edge.source, edge.target),
                    (Endpoint::Existing(_), Endpoint::Existing(_))
                )
                && let Some(previous) = previous_edges.read((from, predicate, to))?
                && evidence::preserve_approval(
                    previous,
                    &mut properties,
                    citation.as_ref(),
                    custom,
                )?
            {
                preserved_approvals.push((predicate, from, to));
                continue;
            }
            if let Some(source) = &fanout {
                ordered_reverse.push(((predicate, to), Cow::Borrowed(source)));
            } else {
                reverse.entry((predicate, to)).or_default().insert(from);
            }
            let key = storage::edge_key(branch, predicate, from, to);
            let value = if custom || citation.is_some() {
                let attrs_json = match citation {
                    Some(record) => record.encode(),
                    None => properties.attrs_json,
                };
                let metadata = EdgeMeta {
                    status: properties.status,
                    weight_cost: properties.weight_cost,
                    confidence: properties.confidence,
                    attrs_json,
                    ..meta
                };
                rkyv::to_bytes::<ArchiveError>(&metadata)?.to_vec().into()
            } else {
                encoded_meta.clone()
            };
            batch.insert(&self.keys[EDGES], revised(&key, revision), value);
        }

        // Keep preserved triples in the per-batch duplicate check above, but never
        // journal them as changes or write another copy of their approval.
        for (predicate, from, to) in preserved_approvals {
            let group = (predicate, from);
            let targets = forward.get_mut(&group).expect("recorded input edge");
            targets.remove(to);
            if targets.is_empty() {
                forward.remove(&group);
            }
        }
        if forward.is_empty() && nodes.is_empty() {
            let commit = Commit {
                revision: base.revision(),
                nodes,
            };
            if let Some(sourcing) = &sourcing {
                // A distinct request can match existing approvals. Subsequent
                // exact retries must return the same receipt after other writes.
                sourcing.record(&mut batch, &self.keys, &commit)?;
                batch.commit()?;
            }
            if let Some((timings, waiting, acquired)) = profile {
                // A profiled ordinary replay did the checks under the writer
                // turn and submitted no posting or storage commit.
                timings.writer_wait = acquired - waiting;
                timings.prepare = acquired.elapsed();
            }
            return Ok((commit, false));
        }

        let prepared = profile.as_ref().map(|_| Instant::now());
        let mut predicate_changes =
            predicate_index::PredicateChanges::new(self.predicate_index, self.posting_touches);
        change_log::stage(
            &mut batch,
            &self.keys,
            branch,
            revision,
            nodes.iter().copied(),
            forward.iter().flat_map(|(&(pred, src), destinations)| {
                destinations.iter().map(move |dst| (src, pred, dst))
            }),
        )?;
        let forward = forward
            .into_iter()
            .map(|(key, bitmap)| (key, Cow::Owned(bitmap)))
            .collect();
        let reverse = if fanout.is_some() {
            ordered_reverse
        } else {
            reverse
                .into_iter()
                .map(|(key, bitmap)| (key, Cow::Owned(bitmap)))
                .collect()
        };
        for (space, postings) in [(FORWARD, forward), (REVERSE, reverse)] {
            base.for_each_posting_patch(
                space,
                postings,
                remove,
                &mut hints,
                |predicate, uid, added, removed, patch| {
                    if space == FORWARD {
                        predicate_changes.record(&base, predicate, uid, added, removed)?;
                    }
                    batch.insert(
                        &self.keys[space],
                        revised(&posting_key(branch, predicate, uid), revision),
                        patch,
                    );
                    Ok(())
                },
            )?;
        }

        predicate_changes.stage(&mut batch, &base, branch, revision)?;

        if self.acl_epochs && !access_postings.is_empty() {
            acl::stage_epoch(&mut batch, &self.keys, branch, revision);
        }
        for ((dimension, value), added) in access_postings {
            let prefix = acl::access_key(branch, dimension, value);
            batch.insert(
                &self.keys[ACL],
                revised(&prefix, revision),
                base.acl_series_patch(&prefix, revision, &added, &RoaringTreemap::new())?,
            );
        }

        batch.insert(&self.keys[META], NEXT_UID, next_uid.to_be_bytes().to_vec());
        batch.insert(
            &self.keys[META],
            NEXT_PRED,
            next_pred.to_be_bytes().to_vec(),
        );
        let commit = Commit { revision, nodes };
        if let Some(sourcing) = &sourcing {
            sourcing.record(&mut batch, &self.keys, &commit)?;
        }
        let change = stage(&mut batch, &commit)?;
        let previous_head = record.head_rev;
        record.head_rev = revision;
        self.publish(&mut batch, &record)?;
        let staged = profile.as_ref().map(|_| Instant::now());
        batch.commit()?;
        self.active_cache
            .record(branch, previous_head, revision, change);
        if let (Some((timings, begun, acquired)), Some(prepared), Some(staged)) =
            (profile, prepared, staged)
        {
            *timings = BatchTimings {
                writer_wait: acquired - begun,
                prepare: prepared - acquired,
                postings: staged - prepared,
                commit: staged.elapsed(),
            };
        }
        Ok((commit, true))
    }
}

pub(crate) fn resolve_endpoint(
    existing: &RoaringTreemap,
    new: &[Uid],
    endpoint: Endpoint,
) -> Result<Uid> {
    match endpoint {
        Endpoint::Existing(uid) if existing.contains(uid) => Ok(uid),
        Endpoint::New(index) => new
            .get(index)
            .copied()
            .ok_or(Error::Invalid("unknown batch node")),
        Endpoint::Existing(_) => Err(Error::Invalid("unknown persisted node")),
    }
}
