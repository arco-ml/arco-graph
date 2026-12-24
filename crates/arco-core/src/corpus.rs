use std::collections::BTreeMap;

use arco_proto::{AccessRing, BranchId, BranchState, GraphBatch, NewNode, RevSeq, ScopeId, Uid};
use fjall::Readable;
use rkyv::{Archive, Deserialize, Serialize};

use crate::graph_write::GraphWrite;
use crate::history::branch_record;
use crate::search::DocumentIndex;
use crate::storage::{CORPUS, latest, revised};
use crate::{ArchiveError, DocumentLinkInput, Error, GraphSnapshot, Result, Vault, aligned};

#[derive(
    Archive,
    Serialize,
    Deserialize,
    Debug,
    Clone,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
)]
pub enum SourceLocation {
    Lines { first: u32, last: u32 },
    Page(u32),
    SheetRow { sheet: String, row: u32 },
}

#[derive(
    Archive,
    Serialize,
    Deserialize,
    Debug,
    Clone,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct Segment {
    pub location: SourceLocation,
    pub text: String,
}

#[derive(
    Archive,
    Serialize,
    Deserialize,
    Debug,
    Clone,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct Entity {
    pub kind: String,
    pub name: String,
}

/// A writer's explicit confirmation that a mention denotes an existing visible node.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntityRef {
    pub entity: Entity,
    pub uid: Uid,
}

#[derive(
    Archive,
    Serialize,
    Deserialize,
    Debug,
    Clone,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct Claim {
    pub subject: Entity,
    pub predicate: String,
    pub object: Entity,
    pub segment: u32,
}

#[derive(Archive, Serialize, Deserialize, Debug, serde::Serialize, serde::Deserialize)]
pub struct CorpusInput {
    pub key: String,
    pub title: String,
    pub original: Vec<u8>,
    pub ring: AccessRing,
    pub scope: ScopeId,
    pub segments: Vec<Segment>,
    pub claims: Vec<Claim>,
}

#[derive(
    Archive,
    Serialize,
    Deserialize,
    Debug,
    Clone,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct ResolvedClaim {
    pub subject_uid: Uid,
    pub predicate: String,
    pub object_uid: Uid,
    pub segment: u32,
    pub subject: Entity,
    pub object: Entity,
}

#[derive(
    Archive,
    Serialize,
    Deserialize,
    Debug,
    Clone,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct CorpusDocument {
    pub key: String,
    pub title: String,
    pub uid: Uid,
    pub branch: BranchId,
    pub revision: RevSeq,
    pub ring: AccessRing,
    pub scope: ScopeId,
    pub segments: Vec<Segment>,
    pub claims: Vec<ResolvedClaim>,
    pub(crate) digest: [u8; 32],
}

/// A readable document version, pinned to a storage view rather than a logical
/// key's current head. Its revision may be the merge publication revision.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DocumentVersion {
    pub key: String,
    pub uid: Uid,
    pub branch: BranchId,
    pub revision: RevSeq,
    pub blake3: [u8; 32],
}

pub(crate) const DOCUMENT: u8 = 1;
pub(crate) const ENTITY: u8 = 2;
// A new index format must use a new tag so old vaults can be backfilled.
pub(crate) const DOCUMENT_INDEX: u8 = 3;

fn index_key(mut document_key: [u8; 49]) -> [u8; 49] {
    document_key[0] = DOCUMENT_INDEX;
    document_key
}

fn prefix(tag: u8, branch: BranchId) -> Vec<u8> {
    [&[tag][..], &branch.to_be_bytes()].concat()
}

fn named(tag: u8, branch: BranchId, id: &[u8; 32]) -> Vec<u8> {
    [prefix(tag, branch).as_slice(), id].concat()
}

/// The name by which the corpus tells two entities apart: canonical, lowercase, single spaces.
pub fn entity_label(label: &str) -> String {
    normalized(label)
}

pub(crate) fn normalized(label: &str) -> String {
    crate::text::canonical_label(label)
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

// Older imports discarded case and condensed whitespace. A caller resubmitting
// the original claims can restore their exact names in a new revision.
fn same_predicates(previous: &[ResolvedClaim], submitted: &[Claim]) -> bool {
    previous.len() == submitted.len()
        && previous.iter().zip(submitted).all(|(stored, input)| {
            stored.predicate == input.predicate
                || crate::text::canonical_label(&stored.predicate)
                    == crate::text::canonical_label(&input.predicate)
        })
}

fn entity_id(entity: &Entity, ring: AccessRing, scope: ScopeId) -> [u8; 32] {
    let kind = normalized(&entity.kind);
    let name = normalized(&entity.name);
    let mut hash = blake3::Hasher::new();
    hash.update(&[ring as u8]);
    hash.update(&scope.to_be_bytes());
    hash.update(&(kind.len() as u64).to_be_bytes());
    hash.update(kind.as_bytes());
    hash.update(name.as_bytes());
    *hash.finalize().as_bytes()
}

#[derive(Clone, Copy)]
enum EntityNode {
    Existing(Uid),
    Pending(usize),
}

impl EntityNode {
    fn uid(self, nodes: &[Uid]) -> Result<Uid> {
        match self {
            Self::Existing(uid) => Ok(uid),
            Self::Pending(index) => nodes
                .get(index)
                .copied()
                .ok_or(Error::Corrupt("missing corpus node")),
        }
    }
}

/// The active version a transaction expects for a document key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expected {
    /// The key has no active version.
    Absent,
    /// The active version is still this document UID.
    Version(Uid),
}

/// The UID of the active version: the latest version whose node is still there.
fn live(base: &GraphSnapshot<'_>, latest: Option<&CorpusDocument>) -> Result<Option<Uid>> {
    Ok(match latest {
        Some(document) if base.node(document.uid)?.is_some() => Some(document.uid),
        _ => None,
    })
}

/// E-72d6: in a shared zone two document keys that differ only by case are one file on Windows.
/// A point lookup in the series of node keys, under a hash of its own.
fn folded_document_id(key: &str) -> [u8; 32] {
    *blake3::hash(format!("document key folded:{}", key.to_lowercase()).as_bytes()).as_bytes()
}

/// The active version of a document key, read as a transaction's `expected` reads it.
fn active_version(base: &GraphSnapshot<'_>, key_id: &[u8; 32]) -> Result<Option<Uid>> {
    let latest = base
        .corpus_version(DOCUMENT, key_id)?
        .map(|bytes| rkyv::from_bytes::<CorpusDocument, ArchiveError>(&aligned(&bytes)))
        .transpose()?;
    live(base, latest.as_ref())
}

/// A document a transaction read without writing it, with the active version it read.
/// The writer checks it in the same turn as the writes (G1: no write skew).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Guard {
    pub key: String,
    pub expected: Expected,
}

/// G11: a `corpus_select` a transaction read, with the revision of its first page. In the
/// writer's turn the set of entities it answers now must be the one it answered then, or the
/// transaction writes nothing (no phantom: an entity that entered or left the selection).
#[derive(Debug, Clone)]
pub struct SelectGuard {
    pub kind: String,
    pub condition: Option<crate::fields::Condition>,
    pub revision: RevSeq,
}

/// One document of a corpus transaction.
#[derive(Debug)]
pub struct DocumentWrite {
    pub input: CorpusInput,
    pub expected: Option<Expected>,
    pub refs: Vec<EntityRef>,
    pub links: Option<DocumentLinkInput>,
    /// Number this new document with the next value of the named sequence. Its key (and title)
    /// must contain `{n}`, which is replaced by the number. Main branch only.
    pub sequence: Option<String>,
    /// The entity this document describes and its fields. `None` writes a version without them.
    pub fields: Option<crate::fields::DocumentFields>,
    /// For a numbered document whose links were computed from its key with a placeholder in
    /// place of `{n}`: the placeholder, which takes the number in the links. A `{n}` that a
    /// link's own text holds stays, as it would computing the links from the final key.
    /// `None` numbers every `{n}` of the links.
    pub links_placeholder: Option<String>,
}

impl DocumentWrite {
    /// Validate final, unnumbered content without opening or writing a vault. Checks the same
    /// input, fields and explicit links as a public transaction. This is not a check of CAS,
    /// branch policy, endpoint visibility or sequence allocation. A numbered writer must still
    /// derive and prepare its final links in the exclusive turn, after numbering (R-015 B4).
    pub fn validate_final_input(&self) -> Result<()> {
        if self.input.key.starts_with(crate::project::RESERVED) {
            return Err(Error::Invalid(
                "document keys under arco-graph/ are kept by the vault for its project and register",
            ));
        }
        check_input(&self.input)?;
        if let Some(fields) = &self.fields {
            crate::fields::check(fields)?;
        }
        if let Some(links) = &self.links {
            links.clone().prepare(&self.input)?;
        }
        Ok(())
    }

    pub fn new(input: CorpusInput) -> Self {
        Self {
            input,
            expected: None,
            refs: Vec::new(),
            links: None,
            sequence: None,
            fields: None,
            links_placeholder: None,
        }
    }
}

/// One document of a committed transaction.
#[derive(Debug)]
pub struct Written {
    pub document: CorpusDocument,
    /// False when the document was identical to its active version.
    pub written: bool,
    /// The sequence and number given to a numbered document.
    pub number: Option<(String, u64)>,
    /// The entity the document describes with its fields, when it has them.
    pub subject_uid: Option<Uid>,
}

enum Planned {
    Unchanged(CorpusDocument, Option<Uid>),
    Write(Box<PlannedWrite>),
}

struct PlannedWrite {
    input: CorpusInput,
    digest: [u8; 32],
    key_id: [u8; 32],
    document: usize,
    entities: BTreeMap<[u8; 32], EntityNode>,
    links: DocumentLinkInput,
    fields: Option<crate::fields::DocumentFields>,
    /// The version this write takes the place of: the key's active pointer before it.
    replaced: Option<Uid>,
}

fn check_input(input: &CorpusInput) -> Result<()> {
    if input.key.trim().is_empty() || input.title.trim().is_empty() {
        return Err(Error::Invalid("document key and title are required"));
    }
    for segment in &input.segments {
        if match &segment.location {
            SourceLocation::Lines { first, last } => *first == 0 || last < first,
            SourceLocation::Page(page) => *page == 0,
            SourceLocation::SheetRow { sheet, row } => *row == 0 || sheet.trim().is_empty(),
        } {
            return Err(Error::Invalid("invalid source location"));
        }
    }
    for claim in &input.claims {
        if claim.segment as usize >= input.segments.len()
            || normalized(&claim.subject.kind).is_empty()
            || normalized(&claim.subject.name).is_empty()
            || normalized(&claim.object.kind).is_empty()
            || normalized(&claim.object.name).is_empty()
            || claim.predicate.trim().is_empty()
        {
            return Err(Error::Invalid("invalid corpus claim"));
        }
    }
    Ok(())
}

impl Vault {
    /// Atomically replaces the current claims for a document key in a branch.
    pub fn import_document(
        &self,
        branch: BranchId,
        input: CorpusInput,
    ) -> Result<(CorpusDocument, bool)> {
        self.store_document(branch, input, None, &[], None)
    }

    /// Binds mentions in this document to known endpoints without reclassifying the
    /// endpoints or sharing the binding with other documents.
    pub fn import_document_with_refs(
        &self,
        branch: BranchId,
        input: CorpusInput,
        refs: &[EntityRef],
    ) -> Result<(CorpusDocument, bool)> {
        self.store_document(branch, input, None, refs, None)
    }

    /// Replaces the document only if its current UID still matches the expected version.
    pub fn import_document_if(
        &self,
        branch: BranchId,
        input: CorpusInput,
        expected: Option<Uid>,
    ) -> Result<(CorpusDocument, bool)> {
        self.store_document(branch, input, Some(expected), &[], None)
    }

    /// Atomically replaces a document and its explicit reference declarations.
    pub fn import_document_with_links(
        &self,
        branch: BranchId,
        input: CorpusInput,
        refs: &[EntityRef],
        links: DocumentLinkInput,
    ) -> Result<(CorpusDocument, bool)> {
        self.store_document(branch, input, None, refs, Some(links))
    }

    /// Optimistic import for filesystem synchronization.
    pub fn import_document_if_with_links(
        &self,
        branch: BranchId,
        input: CorpusInput,
        expected: Option<Uid>,
        links: DocumentLinkInput,
    ) -> Result<(CorpusDocument, bool)> {
        self.store_document(branch, input, Some(expected), &[], Some(links))
    }

    fn store_document(
        &self,
        branch: BranchId,
        input: CorpusInput,
        expected: Option<Option<Uid>>,
        refs: &[EntityRef],
        links: Option<DocumentLinkInput>,
    ) -> Result<(CorpusDocument, bool)> {
        let write = DocumentWrite {
            input,
            expected: expected.map(|uid| uid.map_or(Expected::Absent, Expected::Version)),
            refs: refs.to_vec(),
            links,
            sequence: None,
            fields: None,
            links_placeholder: None,
        };
        match self.transact(branch, vec![write]) {
            // The single-document API keeps its synchronization error.
            Err(Error::DocumentChanged { .. }) => Err(Error::MergeConflict(
                "document changed during synchronization",
            )),
            result => result?
                .pop()
                .map(|item| (item.document, item.written))
                .ok_or(Error::Corrupt("missing committed corpus document")),
        }
    }

    /// Writes several documents in one writer turn, one batch and one revision: all or none.
    ///
    /// Each write may name the active version it expects. A document identical to its active
    /// version is not written again; when no document changes, no revision is created. Entities
    /// named by several writes resolve to one node. A key may appear only once.
    pub fn transact(&self, branch: BranchId, writes: Vec<DocumentWrite>) -> Result<Vec<Written>> {
        self.transact_guarded_for(branch, None, Vec::new(), writes)
    }

    /// [`Vault::transact_guarded_for`] with guards read as a reader who sees every document.
    pub fn transact_guarded(
        &self,
        branch: BranchId,
        guards: Vec<Guard>,
        writes: Vec<DocumentWrite>,
    ) -> Result<Vec<Written>> {
        self.transact_guarded_for(branch, None, guards, writes)
    }

    /// [`Vault::transact`] that also checks documents read but not written. Each guard names a
    /// key and the active version the caller read; if one differs in the writer's turn, the
    /// transaction writes nothing and fails with [`Error::DocumentChanged`] for that key.
    /// Guards are checked even when no write changes anything. A key is guarded once.
    /// With a `reader`, a guard sees what that reader sees: a document outside its rings and
    /// scopes is absent, so a failed guard never tells the reader about it.
    pub fn transact_guarded_for(
        &self,
        branch: BranchId,
        reader: Option<&arco_proto::ReadContext>,
        guards: Vec<Guard>,
        writes: Vec<DocumentWrite>,
    ) -> Result<Vec<Written>> {
        self.transact_with_selections_for(branch, reader, guards, Vec::new(), writes)
    }

    /// Internal project/register writes may use the keys reserved to the vault.
    pub(crate) fn transact_kept(
        &self,
        branch: BranchId,
        reader: Option<&arco_proto::ReadContext>,
        guards: Vec<Guard>,
        writes: Vec<DocumentWrite>,
    ) -> Result<Vec<Written>> {
        self.transact_prepared_for(branch, reader, guards, Vec::new(), writes, |_, _| Ok(None))
    }

    /// [`Vault::transact_guarded_for`] with select guards too (G11). Each one is checked in
    /// the writer's turn, after the key guards: the entities its selection answers at the head
    /// must be those it answered at its revision, seen by the same reader. If not, nothing is
    /// written and the error is [`Error::SelectionChanged`]. A revision after the head, or no
    /// longer kept, is refused, and so is a select guard without a `reader`: what a selection
    /// answers depends on the rings and scopes of who reads it.
    pub fn transact_with_selections_for(
        &self,
        branch: BranchId,
        reader: Option<&arco_proto::ReadContext>,
        guards: Vec<Guard>,
        selections: Vec<SelectGuard>,
        writes: Vec<DocumentWrite>,
    ) -> Result<Vec<Written>> {
        self.transact_with_selections_and_links_for(
            branch,
            reader,
            guards,
            selections,
            writes,
            |_, _| Ok(None),
        )
    }

    /// Like [`Vault::transact_with_selections_for`], but lets the caller derive links from
    /// each final document input, after numbering in the exclusive writer's turn (R-015 B4).
    /// The callback receives the operation's index; `Some` replaces its submitted links,
    /// while `None` keeps them. An error writes nothing and consumes no sequence number.
    /// Derivation must not acquire this vault's writer lock again. The core knows no format.
    pub fn transact_with_selections_and_links_for(
        &self,
        branch: BranchId,
        reader: Option<&arco_proto::ReadContext>,
        guards: Vec<Guard>,
        selections: Vec<SelectGuard>,
        writes: Vec<DocumentWrite>,
        derive_links: impl FnMut(usize, &CorpusInput) -> Result<Option<DocumentLinkInput>>,
    ) -> Result<Vec<Written>> {
        if writes
            .iter()
            .any(|write| write.input.key.starts_with(crate::project::RESERVED))
        {
            return Err(Error::Invalid(
                "document keys under arco-graph/ are kept by the vault for its project and register",
            ));
        }
        self.transact_prepared_for(branch, reader, guards, selections, writes, derive_links)
    }

    fn transact_prepared_for(
        &self,
        branch: BranchId,
        reader: Option<&arco_proto::ReadContext>,
        guards: Vec<Guard>,
        selections: Vec<SelectGuard>,
        writes: Vec<DocumentWrite>,
        mut derive_links: impl FnMut(usize, &CorpusInput) -> Result<Option<DocumentLinkInput>>,
    ) -> Result<Vec<Written>> {
        if writes.is_empty() {
            return Err(Error::Invalid("a transaction needs at least one document"));
        }
        for write in &writes {
            check_input(&write.input)?;
            if let Some(fields) = &write.fields {
                crate::fields::check(fields)?;
            }
            if let Some(name) = &write.sequence {
                crate::sequence::check_name(name)?;
                if branch != crate::MAIN {
                    return Err(Error::Invalid("sequences are only on the main branch"));
                }
                if !write
                    .input
                    .key
                    .contains(crate::sequence::NUMBER_PLACEHOLDER)
                {
                    return Err(Error::Invalid("a numbered document key must contain {n}"));
                }
                if matches!(write.expected, Some(Expected::Version(_))) {
                    return Err(Error::Invalid("a numbered document must be new"));
                }
            }
        }
        let mut guarded = std::collections::BTreeSet::new();
        for guard in &guards {
            if guard.key.trim().is_empty() {
                return Err(Error::Invalid("a guard needs a document key"));
            }
            if !guarded.insert(guard.key.as_str()) {
                return Err(Error::Invalid("a document key is guarded twice"));
            }
        }
        let _turn = self.writer.lock()?;
        let base = GraphSnapshot::open(self.db.snapshot(), &self.keys, branch, None)?;
        let record = branch_record(&base.inner, &self.keys, branch)?;
        if record.state != BranchState::Active {
            return Err(Error::Invalid("branch is closed"));
        }
        let mut seen = GraphSnapshot::open(base.inner.clone(), &self.keys, branch, None)?;
        seen.context = reader.cloned();
        for guard in guards {
            let key_id = *blake3::hash(guard.key.as_bytes()).as_bytes();
            let active = active_version(&seen, &key_id)?;
            let expected = match guard.expected {
                Expected::Absent => None,
                Expected::Version(uid) => Some(uid),
            };
            if active != expected {
                return Err(Error::DocumentChanged {
                    key: guard.key,
                    active,
                });
            }
        }
        if !selections.is_empty() && reader.is_none() {
            return Err(Error::Invalid(
                "a select guard needs the writer's read context",
            ));
        }
        for selection in selections {
            if selection.revision > record.head_rev {
                return Err(Error::Invalid("a select guard revision is after the head"));
            }
            let mut then = GraphSnapshot::open(
                base.inner.clone(),
                &self.keys,
                branch,
                Some(selection.revision),
            )?;
            then.context = reader.cloned();
            let before = then.selection(&selection.kind, selection.condition.as_ref())?;
            let now = seen.selection(&selection.kind, selection.condition.as_ref())?;
            if before != now {
                return Err(Error::SelectionChanged {
                    key: format!("select:{}", selection.kind),
                    revision: selection.revision,
                    entered: (&now - &before).len(),
                    left: (&before - &now).len(),
                });
            }
        }
        // Numbers follow the order of the operations; the counters move only on commit.
        let mut counters = BTreeMap::<String, u64>::new();
        let mut numbers = Vec::with_capacity(writes.len());
        let mut checked = Vec::with_capacity(writes.len());
        let mut keys = std::collections::BTreeSet::new();
        let mut folded = std::collections::BTreeSet::new();
        for (index, mut write) in writes.into_iter().enumerate() {
            let number = match write.sequence.take() {
                Some(name) => {
                    let last = match counters.get(&name) {
                        Some(last) => *last,
                        None => base.sequence_last(&name)?,
                    };
                    let number = last.checked_add(1).ok_or(Error::Exhausted("sequence"))?;
                    counters.insert(name.clone(), number);
                    let text = number.to_string();
                    let placeholder = crate::sequence::NUMBER_PLACEHOLDER;
                    write.input.key = write.input.key.replace(placeholder, &text);
                    write.input.title = write.input.title.replace(placeholder, &text);
                    if let Some(links) = &mut write.links {
                        let placeholder = write.links_placeholder.as_deref().unwrap_or(placeholder);
                        links.number(placeholder, &text);
                    }
                    if let Some(fields) = &mut write.fields {
                        crate::fields::number_fields(fields, number);
                    }
                    write.expected = Some(Expected::Absent);
                    Some((name, number))
                }
                None => None,
            };
            if let Some(links) = derive_links(index, &write.input)? {
                write.links = Some(links);
            }
            if let Some(submitted) = &mut write.links {
                submitted.prepare(&write.input)?;
            }
            let digest = *blake3::hash(&rkyv::to_bytes::<ArchiveError>(&write.input)?).as_bytes();
            let key_id = *blake3::hash(write.input.key.as_bytes()).as_bytes();
            if !keys.insert(key_id) {
                return Err(Error::Invalid(
                    "a document key appears twice in the transaction",
                ));
            }
            if self.ring_ceiling.is_some() && !folded.insert(folded_document_id(&write.input.key)) {
                return Err(Error::Invalid(
                    "two document keys of the transaction differ only by case",
                ));
            }
            numbers.push(number);
            checked.push((write, digest, key_id));
        }
        let mut nodes = Vec::new();
        let mut created = BTreeMap::new();
        let mut planned = Vec::with_capacity(checked.len());
        for (write, digest, key_id) in checked {
            planned.push(self.plan_document(
                &base,
                &record,
                write,
                digest,
                key_id,
                &mut nodes,
                &mut created,
            )?);
        }
        if nodes.is_empty() {
            return planned
                .into_iter()
                .zip(numbers)
                .map(|(plan, number)| match plan {
                    Planned::Unchanged(document, subject_uid) => Ok(Written {
                        document,
                        written: false,
                        number,
                        subject_uid,
                    }),
                    Planned::Write(_) => Err(Error::Corrupt("document write without a node")),
                })
                .collect();
        }
        let mut results = Vec::with_capacity(planned.len());
        let indexed = crate::fields::indexed(&base.inner, &self.keys)?;
        self.apply_graph(
            base,
            GraphBatch {
                nodes,
                edges: vec![],
            },
            GraphWrite::default(),
            |batch, commit| {
                let mut change = crate::fields::ActiveChange::default();
                for (id, index) in &created {
                    let uid = EntityNode::Pending(*index).uid(&commit.nodes)?;
                    batch.insert(
                        &self.keys[CORPUS],
                        revised(&named(ENTITY, branch, id), commit.revision),
                        uid.to_be_bytes().to_vec(),
                    );
                }
                for (name, last) in &counters {
                    batch.insert(
                        &self.keys[CORPUS],
                        revised(
                            &crate::sequence::named(
                                crate::sequence::SEQUENCE,
                                branch,
                                &crate::sequence::counter_id(name),
                            ),
                            commit.revision,
                        ),
                        crate::sequence::counter_value(*last, name),
                    );
                }
                for (plan, number) in planned.into_iter().zip(numbers) {
                    let plan = match plan {
                        Planned::Unchanged(document, subject_uid) => {
                            results.push(Written {
                                document,
                                written: false,
                                number,
                                subject_uid,
                            });
                            continue;
                        }
                        Planned::Write(plan) => plan,
                    };
                    if let Some((name, number)) = &number {
                        batch.insert(
                            &self.keys[CORPUS],
                            revised(
                                &crate::sequence::named(
                                    crate::sequence::SEQUENCE_ENTRY,
                                    branch,
                                    &crate::sequence::entry_id(name, *number),
                                ),
                                commit.revision,
                            ),
                            plan.input.key.as_bytes().to_vec(),
                        );
                    }
                    let PlannedWrite {
                        input,
                        digest,
                        key_id,
                        document,
                        entities,
                        links,
                        fields,
                        replaced,
                    } = *plan;
                    let CorpusInput {
                        key,
                        title,
                        ring,
                        scope,
                        segments,
                        claims,
                        ..
                    } = input;
                    let claims = claims
                        .into_iter()
                        .map(|claim| {
                            let subject_uid = entities[&entity_id(&claim.subject, ring, scope)]
                                .uid(&commit.nodes)?;
                            let object_uid = entities[&entity_id(&claim.object, ring, scope)]
                                .uid(&commit.nodes)?;
                            Ok(ResolvedClaim {
                                subject_uid,
                                predicate: crate::text::canonical_label(&claim.predicate),
                                object_uid,
                                segment: claim.segment,
                                subject: claim.subject,
                                object: claim.object,
                            })
                        })
                        .collect::<Result<Vec<_>>>()?;
                    let result = CorpusDocument {
                        key,
                        title,
                        uid: EntityNode::Pending(document).uid(&commit.nodes)?,
                        branch,
                        revision: commit.revision,
                        ring,
                        scope,
                        segments,
                        claims,
                        digest,
                    };
                    let version_key = revised(&named(DOCUMENT, branch, &key_id), commit.revision);
                    batch.insert(
                        &self.keys[CORPUS],
                        version_key.as_slice(),
                        rkyv::to_bytes::<ArchiveError>(&result)?.to_vec(),
                    );
                    batch.insert(
                        &self.keys[CORPUS],
                        index_key(crate::number(&version_key)?),
                        encode_index(&result)?,
                    );
                    if self.ring_ceiling.is_some() {
                        batch.insert(
                            &self.keys[CORPUS],
                            revised(
                                &named(
                                    crate::node_keys::NODE_KEY,
                                    branch,
                                    &folded_document_id(&result.key),
                                ),
                                commit.revision,
                            ),
                            result.uid.to_be_bytes().to_vec(),
                        );
                    }
                    crate::projection::stage_document(
                        batch,
                        &self.keys,
                        &crate::number(&version_key)?,
                        &result,
                    )?;
                    crate::document_links::stage(batch, &self.keys, &result, links)?;
                    change.removed.extend(replaced);
                    change.added.push(result.uid);
                    let mut subject_uid = None;
                    if let Some(fields) = fields {
                        let uid = entities[&entity_id(&fields.subject, ring, scope)]
                            .uid(&commit.nodes)?;
                        subject_uid = Some(uid);
                        let record = crate::fields::FieldRecord {
                            key: result.key.clone(),
                            revision: commit.revision,
                            subject: fields.subject,
                            subject_uid: uid,
                            fields: fields.fields,
                        };
                        crate::fields::stage(batch, &self.keys, &indexed, result.uid, &record)?;
                    }
                    results.push(Written {
                        document: result,
                        written: true,
                        number,
                        subject_uid,
                    });
                }
                Ok(change)
            },
        )?;
        Ok(results)
    }

    /// Resolves one document write against the base snapshot. New nodes are appended to
    /// `nodes`; entities created by an earlier write of the same transaction are reused.
    #[allow(clippy::too_many_arguments)]
    fn plan_document(
        &self,
        base: &GraphSnapshot<'_>,
        record: &arco_proto::BranchRecord,
        write: DocumentWrite,
        digest: [u8; 32],
        key_id: [u8; 32],
        nodes: &mut Vec<NewNode>,
        created: &mut BTreeMap<[u8; 32], usize>,
    ) -> Result<Planned> {
        let DocumentWrite {
            mut input,
            expected,
            refs,
            links,
            fields,
            ..
        } = write;
        self.zone_accepts(input.ring)?;
        if !crate::acl::branch_accepts(record, input.ring, input.scope, self.main_branch_ring) {
            return Err(Error::AclBranchViolation);
        }
        let previous = base
            .corpus_version(DOCUMENT, &key_id)?
            .map(|bytes| rkyv::from_bytes::<CorpusDocument, ArchiveError>(&aligned(&bytes)))
            .transpose()?;
        if let Some(previous) = &previous
            && (previous.ring != input.ring || previous.scope != input.scope)
        {
            return Err(Error::AclBranchViolation);
        }
        if previous.is_none()
            && self.ring_ceiling.is_some()
            && base
                .corpus_version(crate::node_keys::NODE_KEY, &folded_document_id(&input.key))?
                .is_some()
        {
            return Err(Error::Invalid(
                "document key differs only by case from a key already used in this shared zone",
            ));
        }
        let live_uid = live(base, previous.as_ref())?;
        let expected_uid = expected.map(|expected| match expected {
            Expected::Absent => None,
            Expected::Version(uid) => Some(uid),
        });
        if expected_uid.is_some_and(|uid| uid != live_uid) {
            return Err(Error::DocumentChanged {
                key: input.key,
                active: live_uid,
            });
        }
        let current = previous.as_ref().filter(|_| live_uid.is_some());
        let same_input = current
            .is_some_and(|doc| doc.digest == digest && same_predicates(&doc.claims, &input.claims));
        let previous_links = match current {
            Some(doc) => {
                base.link_record(doc.uid)?
                    .ok_or(Error::Corrupt("missing active document link metadata"))?
                    .links
            }
            None => DocumentLinkInput::default(),
        };
        let same_input = same_input && links.as_ref().is_none_or(|next| next == &previous_links);
        let previous_fields = match current {
            Some(doc) => base.document_record(doc.uid)?,
            None => None,
        };
        let same_input = same_input
            && previous_fields
                .as_ref()
                .map(crate::fields::FieldRecord::input)
                == fields;
        if same_input && refs.is_empty() {
            return Ok(Planned::Unchanged(
                previous.expect("matching live document"),
                previous_fields.map(|record| record.subject_uid),
            ));
        }
        let mut confirmed = BTreeMap::new();
        if let Some(record) = &previous_fields {
            confirmed.insert(
                entity_id(&record.subject, input.ring, input.scope),
                record.subject_uid,
            );
        }
        if let Some(doc) = current {
            for claim in &doc.claims {
                confirmed.insert(
                    entity_id(&claim.subject, input.ring, input.scope),
                    claim.subject_uid,
                );
                confirmed.insert(
                    entity_id(&claim.object, input.ring, input.scope),
                    claim.object_uid,
                );
            }
        }
        if !refs.is_empty() {
            let specified = base.confirmed_entity_refs(&input, &refs)?;
            if same_input
                && specified
                    .iter()
                    .all(|(id, uid)| confirmed.get(id) == Some(uid))
            {
                return Ok(Planned::Unchanged(
                    previous.expect("matching live document"),
                    previous_fields.map(|record| record.subject_uid),
                ));
            }
            confirmed.extend(specified);
        }

        let links = match links {
            Some(submitted) => submitted,
            None if current.is_some_and(|doc| doc.title == input.title) => {
                let node = base.node(live_uid.expect("live document"))?;
                if node.is_some_and(|n| n.raw_blob_id == *blake3::hash(&input.original).as_bytes())
                {
                    previous_links
                } else {
                    DocumentLinkInput::default()
                }
            }
            None => DocumentLinkInput::default(),
        };
        let document = nodes.len();
        nodes.push(NewNode {
            status: Default::default(),
            horizon: 0,
            kind: "document".into(),
            // The digest and the link check above already read the original.
            original: std::mem::take(&mut input.original),
            access_ring: input.ring,
            scope_id: input.scope,
            key: None,
        });
        let mut entities = BTreeMap::new();
        for entity in input
            .claims
            .iter()
            .flat_map(|claim| [&claim.subject, &claim.object])
            .chain(fields.as_ref().map(|fields| &fields.subject))
        {
            let id = entity_id(entity, input.ring, input.scope);
            if entities.contains_key(&id) {
                continue;
            }
            if let Some(uid) = confirmed.get(&id)
                && base.node(*uid)?.is_some()
            {
                entities.insert(id, EntityNode::Existing(*uid));
                continue;
            }
            let prior = base
                .corpus_version(ENTITY, &id)?
                .map(|raw| crate::number(&raw).map(Uid::from_be_bytes))
                .transpose()?;
            if let Some(&old_uid) = confirmed.get(&id)
                && prior != Some(old_uid)
            {
                // A formerly confirmed endpoint disappeared. Resolving by the
                // mention's local name would silently select a different node.
                return Err(Error::Invalid(
                    "confirmed corpus endpoint requires a new reference",
                ));
            }
            let item = if let Some(uid) = prior
                && base.node(uid)?.is_some()
            {
                EntityNode::Existing(uid)
            } else if let Some(&index) = created.get(&id) {
                EntityNode::Pending(index)
            } else {
                let index = nodes.len();
                nodes.push(NewNode {
                    status: Default::default(),
                    horizon: 0,
                    kind: crate::text::canonical_label(&entity.kind),
                    original: entity.name.as_bytes().to_vec(),
                    access_ring: input.ring,
                    scope_id: input.scope,
                    key: None,
                });
                created.insert(id, index);
                EntityNode::Pending(index)
            };
            entities.insert(id, item);
        }
        Ok(Planned::Write(Box::new(PlannedWrite {
            input,
            digest,
            key_id,
            document,
            entities,
            links,
            fields,
            replaced: previous.as_ref().map(|doc| doc.uid),
        })))
    }
}

fn encode_index(document: &CorpusDocument) -> Result<Vec<u8>> {
    let index = DocumentIndex::build(&document.title, &document.segments)?;
    Ok(rkyv::to_bytes::<ArchiveError>(&index)?.to_vec())
}

impl Vault {
    /// Prepare all retained legacy corpus versions without advancing any branch.
    /// This is vault-wide maintenance and should only be called by a trusted local operator.
    pub fn backfill_search_index(&self) -> Result<u64> {
        let _turn = self.writer.lock()?;
        let snapshot = self.db.snapshot();
        let mut count = 0;
        for entry in snapshot.prefix(&self.keys[CORPUS], [DOCUMENT]) {
            let (key, bytes) = entry.into_inner()?;
            let key = index_key(crate::number(&key)?);
            if snapshot.get(&self.keys[CORPUS], key)?.is_some() {
                continue;
            }
            let document = rkyv::from_bytes::<CorpusDocument, ArchiveError>(&aligned(&bytes))?;
            let mut batch = self.db.batch().durability(Some(self.durability));
            batch.insert(&self.keys[CORPUS], key, encode_index(&document)?);
            batch.commit()?;
            count += 1;
        }
        Ok(count)
    }
}

type StoredDocumentVersion = ([u8; 49], fjall::UserValue);

impl GraphSnapshot<'_> {
    /// Resolve the same identity keys used by import, keeping separate compartments separate.
    pub(crate) fn corpus_entity_uids(&self, entity: &Entity) -> Result<Vec<Uid>> {
        let context = self
            .context
            .as_ref()
            .ok_or(Error::Corrupt("read context missing"))?;
        let mut uids = std::collections::BTreeSet::new();
        for ring in [
            AccessRing::Public,
            AccessRing::Operational,
            AccessRing::Coordination,
            AccessRing::Secret,
        ] {
            if ring > context.max_ring {
                break;
            }
            for scope in std::iter::once(0).chain(context.allowed_scopes.iter().copied()) {
                if let Some(raw) = self.corpus_version(ENTITY, &entity_id(entity, ring, scope))? {
                    uids.insert(Uid::from_be_bytes(crate::number(&raw)?));
                }
            }
        }
        Ok(uids.into_iter().collect())
    }

    fn confirmed_entity_refs(
        &self,
        input: &CorpusInput,
        refs: &[EntityRef],
    ) -> Result<BTreeMap<[u8; 32], Uid>> {
        let mentions: std::collections::BTreeSet<_> = input
            .claims
            .iter()
            .flat_map(|claim| [&claim.subject, &claim.object])
            .map(|entity| entity_id(entity, input.ring, input.scope))
            .collect();
        let mut confirmed = BTreeMap::new();
        for reference in refs {
            let id = entity_id(&reference.entity, input.ring, input.scope);
            if !mentions.contains(&id)
                || confirmed
                    .insert(id, reference.uid)
                    .is_some_and(|prior| prior != reference.uid)
            {
                return Err(Error::Invalid(
                    "unused or conflicting corpus entity reference",
                ));
            }
            // Only a live corpus identity already visible at the document's own
            // classification can be cited. An explicitly confirmed UID never
            // becomes the implicit dictionary entry of a different compartment.
            let error = || Error::Invalid("invalid corpus entity reference");
            let node = self.node(reference.uid)?.ok_or_else(error)?;
            if node.access_ring > input.ring || (node.scope_id != 0 && node.scope_id != input.scope)
            {
                return Err(error());
            }
            let target = entity_id(&reference.entity, node.access_ring, node.scope_id);
            let uid = self
                .corpus_version(ENTITY, &target)?
                .map(|bytes| crate::number(&bytes).map(Uid::from_be_bytes))
                .transpose()?;
            if uid != Some(reference.uid) {
                return Err(error());
            }
        }
        Ok(confirmed)
    }

    pub(crate) fn document_index(&self, key: &[u8; 49]) -> Result<Option<DocumentIndex>> {
        self.inner
            .get(&self.keys[CORPUS], index_key(*key))?
            .map(|bytes| {
                rkyv::from_bytes::<DocumentIndex, ArchiveError>(&aligned(&bytes))
                    .map_err(Error::from)
            })
            .transpose()
    }

    pub(crate) fn corpus_version(
        &self,
        tag: u8,
        id: &[u8; 32],
    ) -> Result<Option<fjall::UserValue>> {
        for &(branch, at) in self.lineage.iter().rev() {
            if let Some(version) =
                latest(&self.inner, &self.keys[CORPUS], &named(tag, branch, id), at)?
            {
                return Ok(Some(version));
            }
        }
        Ok(None)
    }

    pub(crate) fn corpus_versions(&self) -> Result<Vec<StoredDocumentVersion>> {
        let mut versions = BTreeMap::new();
        for &(branch, at) in &self.lineage {
            for entry in self
                .inner
                .prefix(&self.keys[CORPUS], prefix(DOCUMENT, branch))
            {
                let (key, bytes) = entry.into_inner()?;
                let key: [u8; 49] = crate::number(&key)?;
                if RevSeq::from_be_bytes(crate::number(&key[41..])?) > at {
                    continue;
                }
                versions.insert(crate::number::<32>(&key[9..41])?, (key, bytes));
            }
        }
        Ok(versions.into_values().collect())
    }

    /// Lists current document versions and claims visible in this snapshot.
    pub fn corpus_documents(&self) -> Result<Vec<CorpusDocument>> {
        let visible = self.read_visibility()?;
        let mut documents = Vec::new();
        for (_, bytes) in self.corpus_versions()? {
            let mut document = rkyv::from_bytes::<CorpusDocument, ArchiveError>(&aligned(&bytes))?;
            if self.node(document.uid)?.is_none() {
                continue;
            }
            document.claims.retain(|claim| {
                visible.bitmap.contains(claim.subject_uid)
                    && visible.bitmap.contains(claim.object_uid)
            });
            documents.push(document);
        }
        documents.sort_by(|a, b| a.key.cmp(&b.key));
        Ok(documents)
    }

    /// The visible active version of a document key, if any.
    pub fn corpus_document(&self, key: &str) -> Result<Option<CorpusDocument>> {
        let Some(bytes) = self.corpus_version(DOCUMENT, blake3::hash(key.as_bytes()).as_bytes())?
        else {
            return Ok(None);
        };
        let document = rkyv::from_bytes::<CorpusDocument, ArchiveError>(&aligned(&bytes))?;
        Ok(self.node(document.uid)?.map(|_| document))
    }

    /// Resolve content known by hash through this branch's retained lineage.
    /// Hidden historical versions are not returned; no active head is replaced.
    pub fn corpus_document_version(
        &self,
        key: &str,
        hash: &[u8; 32],
    ) -> Result<Option<DocumentVersion>> {
        self.document_version_exact(key, hash, None)
    }

    fn document_version_exact(
        &self,
        key: &str,
        hash: &[u8; 32],
        uid: Option<Uid>,
    ) -> Result<Option<DocumentVersion>> {
        for &(branch, limit) in self.lineage.iter().rev() {
            let record = crate::history::branch_record(&self.inner, self.keys, branch)?;
            if self
                .context
                .as_ref()
                .is_some_and(|c| !crate::acl::branch_visible(&record, c))
            {
                continue;
            }
            let mut start = prefix(DOCUMENT, branch);
            start.extend(blake3::hash(key.as_bytes()).as_bytes());
            let mut candidates = vec![];
            for entry in self.inner.prefix(&self.keys[CORPUS], start) {
                let (stored, bytes) = entry.into_inner()?;
                let stored: [u8; 49] = crate::number(&stored)?;
                let revision = RevSeq::from_be_bytes(crate::number(&stored[41..])?);
                if revision <= limit {
                    candidates.push((revision, bytes));
                }
            }
            for (revision, bytes) in candidates.into_iter().rev() {
                let doc = rkyv::from_bytes::<CorpusDocument, ArchiveError>(&aligned(&bytes))?;
                if uid.is_some_and(|wanted| wanted != doc.uid) {
                    continue;
                }
                let mut historical =
                    GraphSnapshot::open(self.inner.clone(), self.keys, branch, Some(revision))?;
                historical.context = self.context.clone();
                if let Some(node) = historical.node(doc.uid)?
                    && node.raw_blob_id == *hash
                {
                    return Ok(Some(DocumentVersion {
                        key: key.into(),
                        uid: doc.uid,
                        branch,
                        revision,
                        blake3: *hash,
                    }));
                }
            }
        }
        Ok(None)
    }

    /// Recover the portable document identity of an existing local citation.
    pub fn cited_document_version(
        &self,
        citation: &arco_proto::EdgeCitation,
    ) -> Result<Option<DocumentVersion>> {
        let record = crate::history::branch_record(&self.inner, self.keys, citation.branch)?;
        if self
            .context
            .as_ref()
            .is_some_and(|c| !crate::acl::branch_visible(&record, c))
        {
            return Ok(None);
        }
        let mut historical = GraphSnapshot::open(
            self.inner.clone(),
            self.keys,
            citation.branch,
            Some(citation.revision),
        )?;
        historical.context = self.context.clone();
        let Some(node) = historical.node(citation.document)? else {
            return Ok(None);
        };
        let doc = historical
            .corpus_documents()?
            .into_iter()
            .find(|d| d.uid == citation.document);
        let Some(doc) = doc else {
            // Legacy writers could cite a still-readable UID after another
            // version became active. Recover its key through retained records.
            for &(branch, limit) in historical.lineage.iter().rev() {
                for entry in historical
                    .inner
                    .prefix(&historical.keys[CORPUS], prefix(DOCUMENT, branch))
                {
                    let (key, bytes) = entry.into_inner()?;
                    let key: [u8; 49] = crate::number(&key)?;
                    if RevSeq::from_be_bytes(crate::number(&key[41..])?) > limit {
                        continue;
                    }
                    let doc = rkyv::from_bytes::<CorpusDocument, ArchiveError>(&aligned(&bytes))?;
                    if doc.uid == citation.document {
                        return historical.document_version_exact(
                            &doc.key,
                            &node.raw_blob_id,
                            Some(doc.uid),
                        );
                    }
                }
            }
            return Ok(None);
        };
        Ok(Some(DocumentVersion {
            key: doc.key,
            uid: doc.uid,
            branch: citation.branch,
            revision: citation.revision,
            blake3: node.raw_blob_id,
        }))
    }

    /// Resolve one logical document key to its visible active version and classification.
    pub fn corpus_document_node(
        &self,
        key: &str,
    ) -> Result<Option<(Uid, arco_proto::NodeEnvelope)>> {
        let Some(uid) = self.active_document(blake3::hash(key.as_bytes()).as_bytes())? else {
            return Ok(None);
        };
        Ok(self.node(uid)?.map(|node| (uid, node)))
    }
}

pub(crate) type CorpusChange = (Vec<u8>, fjall::UserValue);

pub(crate) fn merge_changes(
    base: &GraphSnapshot<'_>,
    parent: &GraphSnapshot<'_>,
    child: &GraphSnapshot<'_>,
    source: &arco_proto::BranchRecord,
    target: &arco_proto::BranchRecord,
    context: &arco_proto::ReadContext,
) -> Result<Vec<CorpusChange>> {
    let mut changes = Vec::new();
    for tag in [
        DOCUMENT,
        ENTITY,
        crate::sequence::SEQUENCE,
        crate::sequence::SEQUENCE_ENTRY,
        crate::node_keys::NODE_KEY,
        crate::node_keys::KEY_OF_NODE,
    ] {
        let mut latest_local = BTreeMap::new();
        for entry in child
            .inner
            .prefix(&child.keys[CORPUS], prefix(tag, source.branch_id))
        {
            let (key, bytes) = entry.into_inner()?;
            let key: [u8; 49] = crate::number(&key)?;
            let revision = RevSeq::from_be_bytes(crate::number(&key[41..])?);
            if revision <= child.revision() {
                latest_local.insert(crate::number::<32>(&key[9..41])?, (key, bytes));
            }
        }
        for (id, (key, proposed)) in latest_local {
            let before = base.corpus_version(tag, &id)?;
            let current = parent.corpus_version(tag, &id)?;
            if before.as_ref() == Some(&proposed) || current.as_ref() == Some(&proposed) {
                continue;
            }
            if before != current {
                return Err(Error::MergeConflict(
                    "divergent corpus document or identity",
                ));
            }
            if !crate::acl::branch_visible(source, context) {
                return Err(Error::AclBranchViolation);
            }
            if tag == DOCUMENT {
                let active = child
                    .corpus_version(crate::projection::ACTIVE_DOCUMENT, &id)?
                    .ok_or(Error::Corrupt("missing active corpus version"))?;
                changes.push((
                    named(crate::projection::ACTIVE_DOCUMENT, target.branch_id, &id),
                    active,
                ));
                let index = match child.inner.get(&child.keys[CORPUS], index_key(key))? {
                    Some(index) => index,
                    None => {
                        let document =
                            rkyv::from_bytes::<CorpusDocument, ArchiveError>(&aligned(&proposed))?;
                        encode_index(&document)?.into()
                    }
                };
                changes.push((named(DOCUMENT_INDEX, target.branch_id, &id), index));
            }
            changes.push((named(tag, target.branch_id, &id), proposed));
        }
    }
    Ok(changes)
}

pub(crate) fn stage_merge(
    batch: &mut fjall::OwnedWriteBatch,
    keys: &crate::storage::Keyspaces,
    changes: Vec<CorpusChange>,
    revision: RevSeq,
) {
    for (key, bytes) in changes {
        batch.insert(&keys[CORPUS], revised(&key, revision), bytes);
    }
}

#[cfg(test)]
mod search_backfill_tests {
    use super::*;
    use crate::{PersistMode, SearchIndex};

    #[test]
    fn backfill_reuses_original_revisions_and_survives_reopen() {
        let directory = tempfile::tempdir().unwrap();
        let vault = Vault::open(directory.path(), PersistMode::Buffer).unwrap();
        for text in ["Original ESP32", "Updated ESP32"] {
            vault
                .import_document(
                    0,
                    CorpusInput {
                        key: "board".into(),
                        title: "Board".into(),
                        original: text.as_bytes().to_vec(),
                        ring: AccessRing::Public,
                        scope: 0,
                        segments: vec![Segment {
                            location: SourceLocation::Lines { first: 1, last: 1 },
                            text: text.into(),
                        }],
                        claims: Vec::new(),
                    },
                )
                .unwrap();
        }
        // Simulate a pre-index vault with retained versions but no derived records.
        let mut batch = vault.db.batch();
        for entry in vault
            .db
            .snapshot()
            .prefix(&vault.keys[CORPUS], [DOCUMENT_INDEX])
        {
            batch.remove(&vault.keys[CORPUS], entry.key().unwrap());
        }
        batch.commit().unwrap();
        let view = vault.snapshot().unwrap();
        let head = view.revision();
        let legacy = SearchIndex::load(&view).unwrap().search("esp32", 10);
        assert_eq!(legacy[0].excerpt, "Updated ESP32");
        assert_eq!(vault.backfill_search_index().unwrap(), 2);
        assert_eq!(vault.backfill_search_index().unwrap(), 0);
        drop(view);
        vault.flush().unwrap();
        drop(vault);

        let reopened = Vault::open(directory.path(), PersistMode::Buffer).unwrap();
        for (revision, text) in [(head - 1, "Original ESP32"), (head, "Updated ESP32")] {
            let view = reopened.snapshot_on(0, Some(revision)).unwrap();
            let versions = view.corpus_versions().unwrap();
            assert!(view.document_index(&versions[0].0).unwrap().is_some());
            let hits = SearchIndex::load(&view).unwrap().search("esp32", 10);
            assert_eq!(hits[0].excerpt, text);
            assert_eq!(hits[0].revision, revision);
        }
        let view = reopened.snapshot().unwrap();
        assert_eq!(view.revision(), head);
        assert_eq!(
            SearchIndex::load(&view).unwrap().search("esp32", 10),
            legacy
        );
    }
}
