#![forbid(unsafe_code)]

mod acl;
mod backup;
mod change_log;
pub mod codec;
mod compact_fanout;
mod corpus;
mod document_links;
mod embedding_cache;
mod error;
mod evidence;
mod evidence_path;
mod fields;
mod forward_read;
mod graph_write;
mod history;
#[cfg(test)]
mod k0_ids_tests;
mod knowledge_alignment;
mod merge;
mod motif;
mod native_revision;
mod node_keys;
mod packed;
mod predicate_index;
mod project;
mod projection;
mod purge;
mod query;
mod rebuild;
mod retention;
mod retire;
mod scopes;
mod search;
mod sequence;
mod snapshot;
mod storage;
mod text;
mod vault;
mod verify;
mod writer;

pub use backup::{BackupManifest, BackupReport, restore_backup};
pub use corpus::{
    Claim, CorpusDocument, CorpusInput, DocumentVersion, DocumentWrite, Entity, EntityRef,
    Expected, Guard, ResolvedClaim, Segment, SelectGuard, SourceLocation, Written, entity_label,
};
pub use document_links::{
    DOCUMENT_LINK_PREDICATE, DocumentLinkInput, DocumentReference, DocumentTarget,
};
pub use embedding_cache::{MAX_EMBEDDING_BATCH, MAX_EMBEDDING_BYTES, PassageEmbeddingCache};
pub use evidence_path::{EvidenceEdge, EvidenceNative, EvidencePath, EvidenceSource, EvidenceView};
pub use fields::{
    Condition, DocumentFields, FIELD_NAME_BYTES, FieldCount, FieldValue, Select, SelectPage,
    SelectRow, SelectSource,
};
pub use knowledge_alignment::{
    KnowledgeAlignment, KnowledgeCitation, KnowledgeReference, KnowledgeState,
};
pub use merge::{DiffCounts, GraphDiff, NativeEdge, NativeSnapshot};
pub use motif::MotifHash;
pub use node_keys::{NODE_KEY_BYTES, check_node_key};
pub use packed::PackReport;
pub use project::{ProjectChange, check_project_name};
pub use projection::{
    CorpusCitation, CorpusPaths, CorpusRelation, ENTITY_RELATIONS_MAX, EntityRelations,
};
pub use purge::PurgeReport;
pub use rebuild::{KeyspaceCopy, RebuildReport};
pub use retention::{PruneResult, Windowed};
pub use search::{Ranked, RankedHit, SearchHit, SearchIndex, SimilarHit};
pub use sequence::{NUMBER_PLACEHOLDER, SEQUENCE_NAME_BYTES, SequencePage};
pub use text::canonical_label;
pub use verify::{KeyspaceCheck, StorageCheck};

use std::path::PathBuf;
use std::time::Duration;

use arco_proto::{AccessRing, BranchRecord, BranchState, RevSeq};
pub use error::{Error, Result};
pub use evidence::validate_edge_properties;
pub use fjall::PersistMode;
use fjall::{Database, Readable, Snapshot};
pub use graph_write::BatchTimings;
use rkyv::rancor::Error as ArchiveError;
use rkyv::util::AlignedVec;
pub use snapshot::GraphSnapshot;
pub use vault::{DEFAULT_BLOCK_CACHE_BYTES, VaultOptions};

use storage::{Keyspaces, META, number};

pub(crate) const MAIN: u64 = 0;
const HEAD: &str = "head_rev";
const NEXT_UID: &str = "next_uid";
const NEXT_PRED: &str = "next_pred";
const NEXT_BRANCH: &str = "next_branch";

/// Time acquiring the write coordinator and committing a successful branch discard.
#[derive(Debug, Default)]
pub struct DiscardTimings {
    pub writer_wait: Duration,
    pub commit: Duration,
}

pub struct Vault {
    path: PathBuf,
    db: Database,
    keys: Keyspaces,
    writer: writer::Writer,
    visibility: acl::VisibilityCache,
    series: history::SeriesCache,
    forward_cache: forward_read::ForwardCache,
    active_cache: fields::ActiveCache,
    predicate_index: bool,
    posting_touches: bool,
    acl_epochs: bool,
    durability: PersistMode,
    native_text_max_bytes: Option<usize>,
    pack_state: std::sync::Mutex<packed::PackState>,
    main_branch_ring: Option<AccessRing>,
    /// K2: Operational for a shared zone, `None` otherwise.
    ring_ceiling: Option<AccessRing>,
}

/// K2: the highest ring of a shared zone.
pub(crate) const SHARED_ZONE_CEILING: AccessRing = AccessRing::Operational;

fn main_branch(revision: RevSeq) -> BranchRecord {
    BranchRecord {
        branch_id: MAIN,
        parent_branch: MAIN,
        fork_rev: 0,
        head_rev: revision,
        min_queryable_rev: 0,
        merged_into_rev: None,
        name: "main".into(),
        premise: String::new(),
        anchor_uid: None,
        outcome_note: String::new(),
        state: BranchState::Active,
        branch_ring: AccessRing::Public,
        required_scopes: Vec::new(),
    }
}

fn counter<const N: usize>(snapshot: &Snapshot, keys: &Keyspaces, name: &str) -> Result<[u8; N]> {
    let value = snapshot
        .get(&keys[META], name)?
        .ok_or(Error::Corrupt("missing counter"))?;
    number(&value)
}

fn predicate_key(name: &str) -> Vec<u8> {
    let mut key = Vec::with_capacity(name.len() + 1);
    key.push(0);
    key.extend(name.as_bytes());
    key
}

fn aligned(bytes: &[u8]) -> AlignedVec<16> {
    let mut result = AlignedVec::with_capacity(bytes.len());
    result.extend_from_slice(bytes);
    result
}

fn next_revision(snapshot: &Snapshot, keys: &Keyspaces) -> Result<RevSeq> {
    u64::from_be_bytes(counter(snapshot, keys, HEAD)?)
        .checked_add(1)
        .ok_or(Error::Exhausted(HEAD))
}

fn timestamp_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| {
            i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{BLOBS, TEXT};
    use arco_proto::{GraphBatch, NewNode};

    #[test]
    fn originals_round_trip_from_flushed_lz4_blocks() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let markdown = b"\xef\xbb\xbfCafe\xcc\x81  \r\n\tindent\n";
        let canonical = "Café\nindent\n";
        let gzip = [
            31, 139, 8, 0, 0, 0, 0, 0, 2, 3, 43, 73, 173, 40, 225, 2, 0, 137, 161, 28, 189, 5, 0,
            0, 0,
        ];
        let mut seed = 0x7654_3210u32;
        let high_entropy: Vec<_> = (0..16384)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                seed as u8
            })
            .collect();
        let fixtures: Vec<&[u8]> = vec![
            markdown,
            canonical.as_bytes(),
            br#"{"name":"Arco","value":42}"#,
            b"nome,valore\r\nArco,42\r\n",
            &gzip,
            &high_entropy,
        ];
        let uids;
        {
            let vault = Vault::open(folder.path(), PersistMode::SyncAll)?;
            uids = vault
                .graph_put_batch(GraphBatch {
                    nodes: fixtures
                        .iter()
                        .map(|&bytes| NewNode::public("artifact", bytes))
                        .collect(),
                    edges: vec![],
                })?
                .nodes;
            vault.keys[BLOBS].rotate_memtable_and_wait()?;
            vault.keys[TEXT].rotate_memtable_and_wait()?;
        }
        let vault = Vault::open(folder.path(), PersistMode::SyncAll)?;
        let snapshot = vault.snapshot()?;
        for (uid, original) in uids.iter().zip(fixtures) {
            assert_eq!(snapshot.original(*uid)?.as_deref(), Some(original));
        }
        let one = snapshot.node(uids[0])?.unwrap();
        let two = snapshot.node(uids[1])?.unwrap();
        assert_ne!(one.raw_blob_id, two.raw_blob_id);
        assert_eq!(one.norm_text_id, two.norm_text_id);
        assert_eq!(
            snapshot.normalized_text(uids[0])?.unwrap().normalized_body,
            canonical
        );
        assert!(snapshot.normalized_text(uids[4])?.is_none());
        Ok(())
    }
}
