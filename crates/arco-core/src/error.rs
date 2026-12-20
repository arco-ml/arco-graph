//! The errors of the core and its `Result`.
use arco_proto::{RevSeq, Uid};
use rkyv::rancor::Error as ArchiveError;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Storage(#[from] fjall::Error),
    #[error(transparent)]
    Archive(#[from] ArchiveError),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("invalid batch: {0}")]
    Invalid(&'static str),
    #[error("graph mutation exceeds the branch access policy")]
    AclBranchViolation,
    #[error("merge conflict: {0}")]
    MergeConflict(&'static str),
    #[error("invalid vault data: {0}")]
    Corrupt(&'static str),
    #[error("revision {requested} was compacted (window starts at {min_available})")]
    RevisionCompacted {
        requested: RevSeq,
        min_available: RevSeq,
    },
    #[error("vault writer lock poisoned")]
    WriterPoisoned,
    #[error("{0} counter exhausted")]
    Exhausted(&'static str),
    #[error("document {key} changed: active version is {}", active.map_or_else(|| "absent".to_owned(), |uid| uid.to_string()))]
    DocumentChanged { key: String, active: Option<Uid> },
    /// G11: a select guard found a different set of entities than at its revision. The text is
    /// the one of a document conflict, with the key `select:<kind>`, so readers of the text of
    /// before still see a conflict; it names how many entities entered and left, never which.
    #[error("document {key} changed: active version is absent")]
    SelectionChanged {
        key: String,
        revision: RevSeq,
        entered: u64,
        left: u64,
    },
    /// K2: the shared zone of a project keeps only what may travel between machines.
    #[error(
        "shared zone: ring {ring:?} is refused, a shared zone accepts only Public and Operational"
    )]
    SharedZoneRing { ring: arco_proto::AccessRing },
    /// E-94e0b29d0a08: a vault that already holds something above Operational, in any branch or
    /// revision, does not open as a shared zone. `names` are the first keys (or UIDs) found.
    /// Without management permission the caller gets the count only: `names` is then empty.
    #[error("{}", holds(*count, names))]
    SharedZoneHolds { count: usize, names: Vec<String> },
}

fn holds(count: usize, names: &[String]) -> String {
    let mut text = format!(
        "shared zone: the vault holds {count} documents or nodes above Operational, in some branch or revision, so it does not open as a shared zone"
    );
    if !names.is_empty() {
        let quoted: Vec<_> = names.iter().map(|name| format!("\"{name}\"")).collect();
        text.push_str("; the first: ");
        text.push_str(&quoted.join(", "));
    }
    text
}

impl Error {
    /// The vault directory is held by another process (Fjall's lock file).
    pub fn is_locked(&self) -> bool {
        matches!(self, Error::Storage(fjall::Error::Locked))
    }
}
