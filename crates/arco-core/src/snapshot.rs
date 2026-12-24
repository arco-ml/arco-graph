//! A consistent read of one branch at one revision, in a reader's context: nodes, originals,
//! normalized text and predicate postings.

use arco_proto::NormTextRecord;
use arco_proto::{BranchId, NodeEnvelope, PredId, ReadContext, RevSeq, Uid};
use fjall::{Readable, Snapshot};
use rkyv::rancor::Error as ArchiveError;
use roaring::RoaringTreemap;

use crate::storage::{
    BLOBS, FORWARD, Keyspaces, NODES, PACKED, PRED, REVERSE, TEXT, latest, node_key, number,
};
use crate::{
    Error, MAIN, Result, acl, aligned, forward_read, history, packed, predicate_key, text,
};

pub struct GraphSnapshot<'a> {
    pub(crate) inner: Snapshot,
    pub(crate) revision: RevSeq,
    pub(crate) catalog_revision: RevSeq,
    pub(crate) lineage: Vec<(BranchId, RevSeq)>,
    pub(crate) context: Option<ReadContext>,
    pub(crate) visibility: Option<&'a acl::VisibilityCache>,
    pub(crate) series: Option<&'a history::SeriesCache>,
    pub(crate) full_branch_access: bool,
    pub(crate) acl_epochs: bool,
    pub(crate) forward_cache: Option<&'a forward_read::ForwardCache>,
    pub(crate) active_cache: Option<&'a crate::fields::ActiveCache>,
    pub(crate) active_generation: u64,
    pub(crate) keys: &'a Keyspaces,
}

impl GraphSnapshot<'_> {
    pub fn branch_id(&self) -> BranchId {
        self.lineage.last().map_or(MAIN, |(branch, _)| *branch)
    }

    pub fn revision(&self) -> RevSeq {
        self.revision
    }

    pub fn node(&self, uid: Uid) -> Result<Option<NodeEnvelope>> {
        Ok(self.stored_node(uid)?.filter(|node| {
            self.context
                .as_ref()
                .is_none_or(|context| acl::node_visible(node, context))
        }))
    }

    /// Resolve tombstones and branch inheritance before applying session ACLs.
    pub(crate) fn stored_node(&self, uid: Uid) -> Result<Option<NodeEnvelope>> {
        for &(branch, revision) in self.lineage.iter().rev() {
            if let Some(bytes) = latest(
                &self.inner,
                &self.keys[NODES],
                &node_key(branch, uid),
                revision,
            )? {
                let node = rkyv::from_bytes::<NodeEnvelope, ArchiveError>(&aligned(&bytes))?;
                return Ok((!node.is_deleted).then_some(node));
            }
        }
        Ok(None)
    }

    pub fn original(&self, uid: Uid) -> Result<Option<Vec<u8>>> {
        let Some(node) = self.node(uid)? else {
            return Ok(None);
        };
        let id = node.raw_blob_id;
        if let Some(value) = self.inner.get(&self.keys[PACKED], id)? {
            return packed::decode(&value, &id).map(Some);
        }
        let bytes = self
            .inner
            .get(&self.keys[BLOBS], id)?
            .ok_or(Error::Corrupt("node references a missing blob"))?;
        packed::unpack_record(&bytes, &id).map(Some)
    }

    pub fn normalized_text(&self, uid: Uid) -> Result<Option<NormTextRecord>> {
        let Some(id) = self.node(uid)?.and_then(|node| node.norm_text_id) else {
            return Ok(None);
        };
        let bytes = self
            .inner
            .get(&self.keys[TEXT], id)?
            .ok_or(Error::Corrupt("node references missing normalized text"))?;
        Ok(Some(rkyv::from_bytes::<NormTextRecord, ArchiveError>(
            &aligned(&bytes),
        )?))
    }

    pub fn outgoing(&self, uid: Uid, predicate: &str) -> Result<RoaringTreemap> {
        self.postings(FORWARD, uid, predicate)
    }

    pub fn incoming(&self, uid: Uid, predicate: &str) -> Result<RoaringTreemap> {
        self.postings(REVERSE, uid, predicate)
    }

    pub(crate) fn predicate_id(&self, predicate: &str) -> Result<Option<PredId>> {
        let predicate = text::canonical_label(predicate);
        if predicate.len() >= u16::MAX as usize {
            // The native dictionary cannot contain this name. The projection index
            // accepts arbitrary UTF-8 predicates through its fixed-width digest.
            return Ok(None);
        }
        self.canonical_predicate_id(&predicate)
    }

    pub(crate) fn canonical_predicate_id(&self, predicate: &str) -> Result<Option<PredId>> {
        self.inner
            .get(&self.keys[PRED], predicate_key(predicate))?
            .map(|value| number(&value).map(u32::from_be_bytes))
            .transpose()
    }

    pub(crate) fn postings(
        &self,
        space: &str,
        uid: Uid,
        predicate: &str,
    ) -> Result<RoaringTreemap> {
        let native_predicate = self.predicate_id(predicate)?;
        let native = |pred| self.adjacency(space, pred, uid, &self.lineage);
        if self.context.is_none() {
            return native_predicate
                .map(native)
                .transpose()
                .map(Option::unwrap_or_default);
        }
        let visibility = self.read_visibility()?;
        let visible = &visibility.bitmap;
        if !visible.contains(uid) {
            return Ok(RoaringTreemap::new());
        }
        let mut result = native_predicate
            .map(native)
            .transpose()?
            .unwrap_or_default()
            & visible;
        let direction = if space == FORWARD {
            arco_proto::Direction::Forward
        } else {
            arco_proto::Direction::Reverse
        };
        result |=
            self.projected_neighbors(uid, &text::canonical_label(predicate), direction, visible)?;
        Ok(result)
    }
}
