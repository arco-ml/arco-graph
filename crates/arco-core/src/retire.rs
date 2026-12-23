//! K7: retired nodes. Retiring is a delete: the tombstone keeps the whole node, earlier
//! revisions still read it, and the key stays taken. Nothing else is stored.

use arco_proto::{NodeEnvelope, Uid};
use fjall::Readable;

use crate::corpus::DOCUMENT;
use crate::storage::{CORPUS, NODES, node_key, revised};
use crate::{ArchiveError, CorpusDocument, GraphSnapshot, Result, aligned, number};

impl GraphSnapshot<'_> {
    /// The newest record of `uid` in this view when it is a tombstone the session may see.
    pub fn retired_node(&self, uid: Uid) -> Result<Option<NodeEnvelope>> {
        for &(branch, revision) in self.lineage.iter().rev() {
            if let Some(bytes) = crate::storage::latest(
                &self.inner,
                &self.keys[NODES],
                &node_key(branch, uid),
                revision,
            )? {
                let node = rkyv::from_bytes::<NodeEnvelope, ArchiveError>(&aligned(&bytes))?;
                let visible = self
                    .context
                    .as_ref()
                    .is_none_or(|context| crate::acl::node_visible(&node, context));
                return Ok((node.is_deleted && visible).then_some(node));
            }
        }
        Ok(None)
    }

    /// Whether this view's history holds a retirement of `uid`, even if it was undone.
    pub fn was_retired(&self, uid: Uid) -> Result<bool> {
        for &(branch, revision) in &self.lineage {
            let key = node_key(branch, uid);
            let range = key.to_vec()..=revised(&key, revision);
            for entry in self.inner.range(&self.keys[NODES], range) {
                let (_, bytes) = entry.into_inner()?;
                if rkyv::from_bytes::<NodeEnvelope, ArchiveError>(&aligned(&bytes))?.is_deleted {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// The node of the newest version of a document key, active or retired. A document has no
    /// node key: it is retired and restored by this UID, like any node.
    pub fn document_uid(&self, key: &str) -> Result<Option<Uid>> {
        let id = blake3::hash(key.as_bytes());
        let Some(bytes) = self.corpus_version(DOCUMENT, id.as_bytes())? else {
            return Ok(None);
        };
        let uid = rkyv::from_bytes::<CorpusDocument, ArchiveError>(&aligned(&bytes))?.uid;
        Ok((self.node(uid)?.is_some() || self.retired_node(uid)?.is_some()).then_some(uid))
    }

    /// The keys of the documents retired in this view, among those the session may see.
    pub fn retired_documents(&self) -> Result<Vec<(Uid, String)>> {
        let mut retired = Vec::new();
        for (_, bytes) in self.corpus_versions()? {
            let document = rkyv::from_bytes::<CorpusDocument, ArchiveError>(&aligned(&bytes))?;
            if self.retired_node(document.uid)?.is_some() {
                retired.push((document.uid, document.key));
            }
        }
        Ok(retired)
    }

    /// The keys of the nodes retired in this view, among those the session may see.
    pub fn retired_node_keys(&self) -> Result<Vec<(Uid, String)>> {
        let mut keys = std::collections::BTreeMap::new();
        for &(branch, _) in &self.lineage {
            let mut prefix = vec![crate::node_keys::KEY_OF_NODE];
            prefix.extend(branch.to_be_bytes());
            for entry in self.inner.prefix(&self.keys[CORPUS], prefix) {
                let key = entry.key()?;
                keys.insert(Uid::from_be_bytes(number(&key[33..41])?), ());
            }
        }
        let mut retired = Vec::new();
        for uid in keys.into_keys() {
            if self.retired_node(uid)?.is_some()
                && let Some(key) = self.node_key(uid)?
            {
                retired.push((uid, key));
            }
        }
        Ok(retired)
    }
}
