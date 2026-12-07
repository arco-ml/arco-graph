use std::collections::BTreeMap;

use arco_proto::{AccessRing, BranchId, BranchState, GraphBatch, NewNode, RevSeq, ScopeId, Uid};
use fjall::Readable;
use rkyv::{Archive, Deserialize, Serialize};

use crate::history::branch_record;
use crate::search::DocumentIndex;
use crate::storage::{CORPUS, latest, revised};
use crate::{
    ArchiveError, DocumentLinkInput, Error, GraphSnapshot, GraphWrite, Result, Vault, aligned,
};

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
    digest: [u8; 32],
}

pub(crate) const DOCUMENT: u8 = 1;
const ENTITY: u8 = 2;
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
        mut links: Option<DocumentLinkInput>,
    ) -> Result<(CorpusDocument, bool)> {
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
        if let Some(submitted) = &mut links {
            submitted.prepare(&input)?;
        }
        let digest = *blake3::hash(&rkyv::to_bytes::<ArchiveError>(&input)?).as_bytes();
        let key_id = blake3::hash(input.key.as_bytes());
        let _turn = self.writer.lock()?;
        let base = GraphSnapshot::open(self.db.snapshot(), &self.keys, branch, None)?;
        let record = branch_record(&base.inner, &self.keys, branch)?;
        if record.state != BranchState::Active {
            return Err(Error::Invalid("branch is closed"));
        }
        if !crate::acl::branch_accepts(&record, input.ring, input.scope) {
            return Err(Error::AclBranchViolation);
        }
        let previous = base
            .corpus_version(DOCUMENT, key_id.as_bytes())?
            .map(|bytes| rkyv::from_bytes::<CorpusDocument, ArchiveError>(&aligned(&bytes)))
            .transpose()?;
        let live_uid = match &previous {
            Some(document) if base.node(document.uid)?.is_some() => Some(document.uid),
            _ => None,
        };
        if expected.is_some_and(|uid| uid != live_uid) {
            return Err(Error::MergeConflict(
                "document changed during synchronization",
            ));
        }
        if let Some(previous) = &previous
            && (previous.ring != input.ring || previous.scope != input.scope)
        {
            return Err(Error::AclBranchViolation);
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
        if same_input && refs.is_empty() {
            return Ok((previous.expect("matching live document"), false));
        }
        let mut confirmed = BTreeMap::new();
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
            let specified = base.confirmed_entity_refs(&input, refs)?;
            if same_input
                && specified
                    .iter()
                    .all(|(id, uid)| confirmed.get(id) == Some(uid))
            {
                return Ok((previous.expect("matching live document"), false));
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
        let CorpusInput {
            key,
            title,
            original,
            ring,
            scope,
            segments,
            claims,
        } = input;
        let mut nodes = vec![NewNode {
            status: Default::default(),
            horizon: 0,
            kind: "document".into(),
            original,
            access_ring: ring,
            scope_id: scope,
        }];
        let mut entities = BTreeMap::new();
        for entity in claims
            .iter()
            .flat_map(|claim| [&claim.subject, &claim.object])
        {
            let id = entity_id(entity, ring, scope);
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
            } else {
                let item = EntityNode::Pending(nodes.len());
                nodes.push(NewNode {
                    status: Default::default(),
                    horizon: 0,
                    kind: crate::text::canonical_label(&entity.kind),
                    original: entity.name.as_bytes().to_vec(),
                    access_ring: ring,
                    scope_id: scope,
                });
                item
            };
            entities.insert(id, item);
        }
        let document_key = named(DOCUMENT, branch, key_id.as_bytes());
        let mut written = None;
        self.apply_graph(
            base,
            GraphBatch {
                nodes,
                edges: vec![],
            },
            GraphWrite::default(),
            |batch, commit| {
                for (id, node) in &entities {
                    if matches!(node, EntityNode::Pending(_)) {
                        batch.insert(
                            &self.keys[CORPUS],
                            revised(&named(ENTITY, branch, id), commit.revision),
                            node.uid(&commit.nodes)?.to_be_bytes().to_vec(),
                        );
                    }
                }
                let claims = claims
                    .into_iter()
                    .map(|claim| {
                        let subject_uid =
                            entities[&entity_id(&claim.subject, ring, scope)].uid(&commit.nodes)?;
                        let object_uid =
                            entities[&entity_id(&claim.object, ring, scope)].uid(&commit.nodes)?;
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
                    uid: commit.nodes[0],
                    branch,
                    revision: commit.revision,
                    ring,
                    scope,
                    segments,
                    claims,
                    digest,
                };
                let version_key = revised(&document_key, commit.revision);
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
                crate::projection::stage_document(
                    batch,
                    &self.keys,
                    &crate::number(&version_key)?,
                    &result,
                )?;
                crate::document_links::stage(batch, &self.keys, &result, links)?;
                written = Some(result);
                Ok(())
            },
        )?;
        Ok((
            written.ok_or(Error::Corrupt("missing committed corpus document"))?,
            true,
        ))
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

type DocumentVersion = ([u8; 49], fjall::UserValue);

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

    pub(crate) fn corpus_versions(&self) -> Result<Vec<DocumentVersion>> {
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
) -> Result<Vec<CorpusChange>> {
    let context = arco_proto::ReadContext {
        max_ring: target.branch_ring,
        allowed_scopes: target.required_scopes.clone(),
    };
    let mut changes = Vec::new();
    for tag in [DOCUMENT, ENTITY] {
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
            if !crate::acl::branch_visible(source, &context) {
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
