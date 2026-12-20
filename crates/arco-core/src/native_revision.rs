//! K5b1: a stable native key names a logical node. Replacing its content versions the
//! envelope, not the UID/key or an existing immutable blob. Uses the ordinary merge staging.
use crate::storage::{BLOBS, PACKED, TEXT};
use crate::{Error, Result, Vault, acl, history, next_revision, text, timestamp_ms};
use arco_proto::{
    BranchId, BranchState, Commit, NewNode, NodeEnvelope, RawBlobRecord, ReadContext,
};
use fjall::Readable;
use rkyv::rancor::Error as ArchiveError;

impl Vault {
    /// Replace a visible keyed native node only if its envelope still equals `expected`.
    /// No renaming or new UID. A semantically identical retry consumes no revision; a stale
    /// read, branch policy violation or unseen destination classification writes nothing.
    pub fn revise_keyed_node(
        &self,
        branch: BranchId,
        input: NewNode,
        expected: &NodeEnvelope,
        context: &ReadContext,
    ) -> Result<Commit> {
        let key = input
            .key
            .as_deref()
            .ok_or(Error::Invalid("native revision requires a stable key"))?;
        crate::check_node_key(key)?;
        if input.kind.trim().is_empty() {
            return Err(Error::Invalid("node kind is empty"));
        }
        self.zone_accepts(input.access_ring)?;
        if input.access_ring > context.max_ring
            || (input.scope_id != 0 && !context.allowed_scopes.contains(&input.scope_id))
        {
            return Err(Error::AclBranchViolation);
        }
        let mut turn = self.writer.lock()?;
        let view = self.snapshot_for(branch, None, context)?;
        let mut record = history::branch_record(&view.inner, &self.keys, branch)?;
        if record.state != BranchState::Active {
            return Err(Error::Invalid("branch is closed"));
        }
        let uid = view
            .node_by_key(key)?
            .ok_or(Error::Invalid("unknown keyed node"))?;
        let before = view
            .node(uid)?
            .ok_or(Error::Invalid("unknown keyed node"))?;
        if &before != expected {
            return Err(Error::MergeConflict("node changed since read"));
        }
        if !acl::branch_accepts(
            &record,
            before.access_ring,
            before.scope_id,
            self.main_branch_ring,
        ) || !acl::branch_accepts(
            &record,
            input.access_ring,
            input.scope_id,
            self.main_branch_ring,
        ) {
            return Err(Error::AclBranchViolation);
        }
        let kind = text::canonical_label(&input.kind);
        let normalized = if self
            .native_text_max_bytes
            .is_none_or(|limit| input.original.len() <= limit)
        {
            text::normalized(&kind, &input.original)
        } else {
            None
        };
        let hash = *blake3::hash(&input.original).as_bytes();
        let mut node = NodeEnvelope {
            raw_blob_id: hash,
            norm_text_id: normalized.as_ref().map(|(id, _)| *id),
            kind,
            horizon: input.horizon,
            status: input.status,
            access_ring: input.access_ring,
            scope_id: input.scope_id,
            updated_at_ms: before.updated_at_ms,
            is_deleted: false,
        };
        if node == before {
            return Ok(Commit {
                revision: record.head_rev,
                nodes: vec![uid],
            });
        }
        node.updated_at_ms = timestamp_ms();
        let revision = next_revision(&view.inner, &self.keys)?;
        let mut batch = self.db.batch().durability(Some(self.durability));
        if let Some((id, normalized)) = normalized
            && !view.inner.contains_key(&self.keys[TEXT], id)?
        {
            batch.insert(
                &self.keys[TEXT],
                id.to_vec(),
                rkyv::to_bytes::<ArchiveError>(&normalized)?.to_vec(),
            );
        }
        if !view.inner.contains_key(&self.keys[BLOBS], hash)?
            && !view.inner.contains_key(&self.keys[PACKED], hash)?
        {
            let original = RawBlobRecord {
                raw_blake3: hash,
                original_len: input.original.len() as u64,
                media_hint: String::new(),
                raw_bytes: input.original,
            };
            batch.insert(
                &self.keys[BLOBS],
                hash.to_vec(),
                rkyv::to_bytes::<ArchiveError>(&original)?.to_vec(),
            );
        }
        turn.hints.clear_branch(branch);
        crate::merge::stage_native_revision(
            &mut batch,
            &view,
            branch,
            revision,
            (self.predicate_index, self.posting_touches),
            uid,
            node,
        )?;
        if self.acl_epochs {
            acl::stage_epoch(&mut batch, &self.keys, branch, revision);
        }
        record.head_rev = revision;
        self.publish(&mut batch, &record)?;
        batch.commit()?;
        Ok(Commit {
            revision,
            nodes: vec![uid],
        })
    }
}
