#![forbid(unsafe_code)]

mod document_rules;
mod extract;
mod pack;
mod prose;
mod relations;
mod sync;

pub use arco_core::{SearchHit, SearchIndex, SimilarHit};
pub use extract::{Format, extract};
pub use relations::{Citation, CorpusGraph, Relation};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

pub use pack::{PackImport, ScopeMapping, export_pack, import_pack};
pub use sync::{SyncBinding, SyncOutcome, sync_markdown};
