#![forbid(unsafe_code)]

mod document_links;
mod extract;
mod knowledge;
mod knowledge_apply;
mod knowledge_compare;
mod knowledge_forbidden;
mod knowledge_import;
mod knowledge_pending;
mod knowledge_text;
mod pack;
mod relations;
mod sync;

pub use arco_core::{SearchHit, SearchIndex, SimilarHit};
pub use arco_proto::ExtractionEvent;
pub use document_links::{DocumentLinkProfile, markdown_document_links};
pub use extract::{ExtractionProfile, Format, extract, extract_with_profile, extract_with_rules};
pub use relations::{Citation, CorpusGraph, Relation};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

pub use knowledge::{
    KnowledgeExport, Skipped, canonical, document_key, entity_key, export_knowledge, file_of,
    local_document_key,
};
pub use knowledge_apply::{
    ConflictBranch, ImportChoice, ImportMode, KnowledgeSync, sync_knowledge, sync_knowledge_with,
};
pub use knowledge_compare::{
    KnowledgeComparison, KnowledgeOutcome, KnowledgeProblem, compare_knowledge,
    compare_knowledge_missing, compare_knowledge_missing_for, import_knowledge_with_alignment,
};
pub use knowledge_forbidden::{DeclaredSecret, FRAGMENT_BYTES, Relativized, declare_secret};
pub use knowledge_import::{External, KnowledgeImport, check_import_target, import_knowledge};
pub use knowledge_pending::{SupersededCitation, export_knowledge_with_operational};
pub use knowledge_text::{export_knowledge_text, import_knowledge_text};
pub use pack::{
    PACK_BRANCH, PackImport, ScopeMapping, SequenceName, export_pack, import_pack,
    incomplete_restore,
};
pub use sync::{
    SyncBinding, SyncOutcome, sync_markdown, sync_markdown_with_profile,
    sync_markdown_with_profiles,
};
