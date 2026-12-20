#![forbid(unsafe_code)]

mod extraction;
pub use extraction::ExtractionEvent;

use rkyv::{Archive, Deserialize, Serialize};

pub type Uid = u64;
pub type PredId = u32;
pub type BranchId = u64; // 0 = Ramo radice ("main")
pub type ScopeId = u32; // 0 = Scope globale ("global")
pub type RevSeq = u64; // Contatore monotono persistente assegnato dal VaultWriteCoordinator

#[derive(
    Archive,
    Serialize,
    Deserialize,
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
)]
#[repr(u8)]
#[derive(Default)]
pub enum EpistemicStatus {
    #[default]
    Extracted = 0,
    Inferred = 1,
    Approved = 2,
    DeadEnd = 3,
    RolledBack = 4,
}

#[derive(
    Archive,
    Serialize,
    Deserialize,
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    serde::Serialize,
    serde::Deserialize,
)]
#[repr(u8)]
pub enum AccessRing {
    Public = 0,
    Operational = 1,
    Coordination = 2,
    Secret = 3,
}

#[derive(
    Archive,
    Serialize,
    Deserialize,
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
)]
#[repr(u8)]
pub enum BranchState {
    Active = 0,
    Merged = 1,
    Discarded = 2,
}

#[derive(Archive, Serialize, Deserialize, Debug)]
pub struct RawBlobRecord {
    pub raw_blake3: [u8; 32], // Calcolato SEMPRE sui byte grezzi prima della compressione
    pub original_len: u64,
    pub media_hint: String, // Informativo (es. "text/markdown", "application/json", "binary"), non guida la perdita di byte
    pub raw_bytes: Vec<u8>, // Byte originali esatti (compressi su disco dal keyspace LZ4 di Fjall)
}

#[derive(Archive, Serialize, Deserialize, Debug)]
pub struct NormTextRecord {
    pub kind: String,
    pub canonical_title: String,
    pub normalized_body: String, // Vista separata (LF, no-BOM, NFC) usata solo per ricerca/matching
}

#[derive(Archive, Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct NodeEnvelope {
    pub raw_blob_id: [u8; 32],
    pub norm_text_id: Option<[u8; 32]>,
    pub kind: String,
    pub horizon: u8,
    pub status: EpistemicStatus,
    pub access_ring: AccessRing,
    pub scope_id: ScopeId,
    pub updated_at_ms: i64,
    pub is_deleted: bool,
}

/// Patch incrementale o Checkpoint cumulativo SEMPRE relativo alla base del ramo corrente:
/// - Su `main` (BranchId = 0), il checkpoint contiene gli archi attivi in `added_bytes` e lascia `removed_bytes` vuoto.
/// - Su un ramo figlio `B` (BranchId > 0): `is_branch_checkpoint = true` contiene il delta netto cumulativo
///   (`cum_added_on_B`, `cum_removed_on_B`) rispetto a `(B.parent_branch, B.fork_rev)`,
///   preservando integralmente le rimozioni di archi ereditati dagli antenati.
#[derive(Archive, Serialize, Deserialize, Debug)]
pub struct PostingPatch {
    pub is_branch_checkpoint: bool,
    pub added_bytes: Vec<u8>,   // RoaringTreemap serializzata
    pub removed_bytes: Vec<u8>, // RoaringTreemap serializzata
}

#[derive(Archive, Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct EdgeMeta {
    pub status: EpistemicStatus,
    pub weight_cost: f32,
    pub confidence: u8,
    pub attrs_json: Vec<u8>,
    pub updated_at_ms: i64,
    pub is_deleted: bool,
}

#[derive(Archive, Serialize, Deserialize, Debug, serde::Serialize, serde::Deserialize)]
pub struct BranchRecord {
    pub branch_id: BranchId,
    pub parent_branch: BranchId,
    pub fork_rev: RevSeq,
    pub head_rev: RevSeq,
    pub min_queryable_rev: RevSeq,
    pub merged_into_rev: Option<RevSeq>,
    pub name: String,
    pub premise: String,
    pub anchor_uid: Option<Uid>,
    pub outcome_note: String,
    pub state: BranchState,
    pub branch_ring: AccessRing,
    pub required_scopes: Vec<ScopeId>, // Ordinati e unici (escluso 0 che è sempre implicito)
}

#[derive(Archive, Serialize, Deserialize, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewNode {
    #[serde(default)]
    pub status: EpistemicStatus,
    #[serde(default)]
    pub horizon: u8,
    pub kind: String,
    pub original: Vec<u8>,
    pub access_ring: AccessRing,
    pub scope_id: ScopeId,
    /// Stable key `<progetto>:<tipo>/<nome>` (NFC), unique in the view of a branch.
    /// Skipped by rkyv so that receipts of sourced batches written before keys keep their bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[rkyv(with = rkyv::with::Skip)]
    pub key: Option<String>,
}

impl NewNode {
    pub fn public(kind: impl Into<String>, original: impl Into<Vec<u8>>) -> Self {
        Self {
            status: EpistemicStatus::Extracted,
            horizon: 0,
            kind: kind.into(),
            original: original.into(),
            access_ring: AccessRing::Public,
            scope_id: 0,
            key: None,
        }
    }
}

#[derive(
    Archive,
    Serialize,
    Deserialize,
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
)]
pub enum Endpoint {
    Existing(Uid),
    New(usize),
}

#[derive(Archive, Serialize, Deserialize, Debug, serde::Serialize, serde::Deserialize)]
pub struct NewEdge {
    #[serde(flatten)]
    pub properties: EdgeProperties,
    pub source: Endpoint,
    pub predicate: String,
    pub target: Endpoint,
}

/// Client-supplied edge metadata. The citation namespace is reserved for verified evidence.
#[derive(
    Archive, Serialize, Deserialize, Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize,
)]
#[serde(default, deny_unknown_fields)]
pub struct EdgeProperties {
    pub status: EpistemicStatus,
    pub weight_cost: f32,
    pub confidence: u8,
    pub attrs_json: Vec<u8>,
}

impl Default for EdgeProperties {
    fn default() -> Self {
        Self {
            status: EpistemicStatus::Extracted,
            weight_cost: 0.0,
            confidence: 100,
            attrs_json: Vec::new(),
        }
    }
}

/// Inclusive, one-based line range in the original UTF-8 document.
#[derive(
    Archive,
    Serialize,
    Deserialize,
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct LineRange {
    pub first: u32,
    pub last: u32,
}

/// A citation identifies the view of the document used for extraction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EdgeCitation {
    pub document: Uid,
    pub branch: BranchId,
    pub revision: RevSeq,
    pub lines: LineRange,
}

#[derive(Archive, Serialize, Deserialize, Debug)]
pub struct SourcedEdge {
    pub edge: NewEdge,
    pub lines: LineRange,
}

/// A batch extracted from a single original already visible on the destination branch.
#[derive(Archive, Serialize, Deserialize, Debug)]
pub struct SourcedBatch {
    pub document: Uid,
    pub nodes: Vec<NewNode>,
    pub edges: Vec<SourcedEdge>,
}

#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct GraphBatch {
    pub nodes: Vec<NewNode>,
    pub edges: Vec<NewEdge>,
}

#[derive(Archive, Serialize, Deserialize, Debug, serde::Serialize, serde::Deserialize)]
pub struct Commit {
    pub revision: RevSeq,
    pub nodes: Vec<Uid>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ReadContext {
    pub max_ring: AccessRing,
    pub allowed_scopes: Vec<ScopeId>,
}

impl Default for ReadContext {
    fn default() -> Self {
        Self {
            max_ring: AccessRing::Public,
            allowed_scopes: vec![],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BranchPolicy {
    pub ring: AccessRing,
    pub scopes: Vec<ScopeId>,
}

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub enum Direction {
    Forward,
    Reverse,
    Both,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum Pattern {
    Predicate(String),
    Status(EpistemicStatus),
    Horizon(u8),
    Text(String),
    Motif([u8; 16]),
    All(Vec<Pattern>),
    Any(Vec<Pattern>),
    Not(Box<Pattern>),
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GuardHint {
    pub name: String,
    pub premise: String,
    pub outcome: String,
    pub state: BranchState,
}
