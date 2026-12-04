#![forbid(unsafe_code)]

mod document_links;
mod extract;
mod pack;
mod relations;
mod sync;

pub use arco_core::{SearchHit, SearchIndex, SimilarHit};
pub use arco_proto::ExtractionEvent;
pub use document_links::{DocumentLinkProfile, markdown_document_links};
pub use extract::{ExtractionProfile, Format, extract, extract_with_profile, extract_with_rules};
pub use relations::{Citation, CorpusGraph, Relation};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

pub use pack::{PackImport, ScopeMapping, export_pack, import_pack};
pub use sync::{
    SyncBinding, SyncOutcome, sync_markdown, sync_markdown_with_profile,
    sync_markdown_with_profiles,
};
