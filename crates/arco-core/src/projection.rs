//! An immutable document version contributes one posting per distinct claimed edge.
//! A branch-versioned pointer chooses which document UID supports each logical key.
use std::collections::{BTreeMap, BTreeSet};

use arco_proto::{BranchId, Direction, RevSeq, Uid};
use fjall::{Database, OwnedWriteBatch, Readable};
use rkyv::{Archive, Deserialize, Serialize};
use roaring::RoaringTreemap;

use crate::DOCUMENT_LINK_PREDICATE;
use crate::corpus::{CorpusDocument, DOCUMENT, Entity, SourceLocation};
use crate::storage::{CORPUS, Keyspaces, META};
use crate::{ArchiveError, Error, GraphSnapshot, PersistMode, Result, aligned, number};

mod paths;
pub use paths::{CorpusPaths, ENTITY_RELATIONS_MAX, EntityRelations};

// Only ACTIVE_DOCUMENT is a branch-versioned series, suitable for retention pruning.
// Posting keys contain globally unique document UIDs. They can span vault branches.
pub(crate) const ACTIVE_DOCUMENT: u8 = 4;
pub(crate) const OUT: u8 = 5;
pub(crate) const IN: u8 = 6;
pub(crate) const PREDICATE: u8 = 7;
const LEGACY_INDEX_HEAD: &str = "corpus_projection_v1_head";
pub(crate) const INDEX_HEAD: &str = "corpus_projection_v2_head";

pub(crate) fn publish_head(batch: &mut OwnedWriteBatch, keys: &Keyspaces, revision: RevSeq) {
    // Both formats use the same posting layout. A read-only reopen by v1 must
    // not replay its old, non-NFC keys after a v2 repair.
    for head in [
        LEGACY_INDEX_HEAD,
        INDEX_HEAD,
        crate::document_links::INDEX_HEAD,
    ] {
        batch.insert(&keys[META], head, revision.to_be_bytes());
    }
}

#[derive(Archive, Serialize, Deserialize, Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CorpusCitation {
    pub document: Uid,
    pub key: String,
    pub branch: BranchId,
    pub revision: RevSeq,
    pub location: SourceLocation,
}

#[derive(Archive, Serialize, Deserialize, Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct CorpusRelation {
    pub subject_uid: Uid,
    pub subject: Entity,
    pub predicate: String,
    pub object_uid: Uid,
    pub object: Entity,
    pub sources: Vec<CorpusCitation>,
}

impl CorpusRelation {
    fn identity(&self) -> (Uid, String, Uid) {
        (self.subject_uid, self.predicate.clone(), self.object_uid)
    }
}

// A digest keeps Fjall keys bounded even for long schema-less predicate names.
// Layout OUT/IN: tag, bound UID, predicate digest, other UID, document hash, document UID.
// Layout PREDICATE: tag, predicate digest, subject UID, object UID, document hash, document UID.
fn incident_prefix(tag: u8, uid: Uid, predicate: Option<&str>) -> Vec<u8> {
    let mut key = vec![tag];
    key.extend_from_slice(&uid.to_be_bytes());
    if let Some(predicate) = predicate {
        key.extend_from_slice(blake3::hash(predicate.as_bytes()).as_bytes());
    }
    key
}

fn predicate_prefix(predicate: &str) -> Vec<u8> {
    let mut key = vec![PREDICATE];
    key.extend_from_slice(blake3::hash(predicate.as_bytes()).as_bytes());
    key
}

fn posting_keys(
    subject: Uid,
    predicate: &str,
    object: Uid,
    version: &[u8; 49],
    document: Uid,
) -> [Vec<u8>; 3] {
    let mut forward = incident_prefix(OUT, subject, Some(predicate));
    forward.extend_from_slice(&object.to_be_bytes());
    let mut reverse = incident_prefix(IN, object, Some(predicate));
    reverse.extend_from_slice(&subject.to_be_bytes());
    let mut by_predicate = predicate_prefix(predicate);
    by_predicate.extend_from_slice(&subject.to_be_bytes());
    by_predicate.extend_from_slice(&object.to_be_bytes());
    let mut keys = [forward, reverse, by_predicate];
    for key in &mut keys {
        key.extend_from_slice(&version[9..41]);
        key.extend_from_slice(&document.to_be_bytes());
    }
    keys
}

pub(crate) fn stage_document(
    batch: &mut OwnedWriteBatch,
    keys: &Keyspaces,
    version: &[u8; 49],
    doc: &CorpusDocument,
) -> Result<()> {
    let mut active = *version;
    active[0] = ACTIVE_DOCUMENT;
    batch.insert(&keys[CORPUS], active, doc.uid.to_be_bytes());
    let mut groups = BTreeMap::new();
    for claim in &doc.claims {
        let rel = groups
            .entry((claim.subject_uid, &claim.predicate, claim.object_uid))
            .or_insert_with(|| CorpusRelation {
                subject_uid: claim.subject_uid,
                subject: claim.subject.clone(),
                predicate: claim.predicate.clone(),
                object_uid: claim.object_uid,
                object: claim.object.clone(),
                sources: vec![],
            });
        let location = &doc
            .segments
            .get(claim.segment as usize)
            .ok_or(Error::Corrupt("missing claim segment"))?
            .location;
        if !rel
            .sources
            .iter()
            .any(|source| source.location == *location)
        {
            rel.sources.push(CorpusCitation {
                document: doc.uid,
                key: doc.key.clone(),
                branch: doc.branch,
                revision: doc.revision,
                location: location.clone(),
            });
        }
    }
    for ((subject, predicate, object), relation) in groups {
        let [forward, reverse, by_predicate] =
            posting_keys(subject, predicate, object, version, doc.uid);

        batch.insert(
            &keys[CORPUS],
            &forward[..],
            rkyv::to_bytes::<ArchiveError>(&relation)?.as_ref(),
        );
        batch.insert(&keys[CORPUS], reverse, &forward[..]);
        batch.insert(&keys[CORPUS], by_predicate, forward);
    }
    Ok(())
}

pub(crate) fn prepare(db: &Database, keys: &Keyspaces, durability: PersistMode) -> Result<()> {
    let snapshot = db.snapshot();
    let projections_current = crate::predicate_index::aligned_head(&snapshot, keys, INDEX_HEAD)?;
    let document_ids_current =
        crate::predicate_index::aligned_head(&snapshot, keys, crate::document_links::INDEX_HEAD)?;
    if projections_current && document_ids_current {
        return Ok(());
    }
    let old_index_current =
        crate::predicate_index::aligned_head(&snapshot, keys, LEGACY_INDEX_HEAD)?;
    // Earlier writers lowercased after NFC, which can produce a decomposed name.
    // Re-key just these claims when the previous index is already current. Never
    // reconstruct missing case or spaces, or change any document or graph revision.
    for entry in snapshot.prefix(&keys[CORPUS], [DOCUMENT]) {
        let (key, bytes) = entry.into_inner()?;
        let version = number(&key)?;
        let mut document = rkyv::from_bytes::<CorpusDocument, ArchiveError>(&aligned(&bytes))?;
        let mut batch = db.batch().durability(Some(durability));
        let add_document_id = !document_ids_current
            && !crate::document_links::has_record(&snapshot, keys, document.uid)?;
        if add_document_id {
            // Previous formats already retain path identity. Declarations can be
            // reconstructed only by explicitly importing with the desired parser.
            crate::document_links::stage(&mut batch, keys, &document, Default::default())?;
        }
        let mut changed = false;
        for claim in &mut document.claims {
            if !unicode_normalization::is_nfc(&claim.predicate) {
                for obsolete in posting_keys(
                    claim.subject_uid,
                    &claim.predicate,
                    claim.object_uid,
                    &version,
                    document.uid,
                ) {
                    batch.remove(&keys[CORPUS], obsolete);
                }
                claim.predicate = crate::text::canonical_label(&claim.predicate);
                changed = true;
            }
        }
        if old_index_current && !changed {
            if add_document_id {
                batch.commit()?;
            }
            continue;
        }
        stage_document(&mut batch, keys, &version, &document)?;
        batch.commit()?;
    }
    let mut batch = db.batch().durability(Some(durability));
    publish_head(
        &mut batch,
        keys,
        RevSeq::from_be_bytes(crate::counter::<8>(&snapshot, keys, crate::HEAD)?),
    );
    batch.commit()?;
    Ok(())
}

impl GraphSnapshot<'_> {
    pub(crate) fn has_projected_predicate(&self, predicate: &str) -> Result<bool> {
        if predicate == DOCUMENT_LINK_PREDICATE && self.has_document_link_sources()? {
            return Ok(true);
        }
        self.inner
            .prefix(&self.keys[CORPUS], predicate_prefix(predicate))
            .next()
            .map(|entry| entry.key())
            .transpose()
            .map(|entry| entry.is_some())
            .map_err(Error::from)
    }

    pub(crate) fn has_projected_supports(&self) -> Result<bool> {
        Ok(self.has_document_link_sources()?
            || self
                .inner
                .prefix(&self.keys[CORPUS], [OUT])
                .next()
                .map(|entry| entry.key())
                .transpose()?
                .is_some())
    }

    /// During a merge a deletion must conflict with a concurrent new source for
    /// an incident edge, even when that edge has no native posting.
    pub(crate) fn added_incident_support(&self, base: &Self, uid: Uid) -> Result<bool> {
        for &tag in &[OUT, IN] {
            for entry in self
                .inner
                .prefix(&self.keys[CORPUS], incident_prefix(tag, uid, None))
            {
                let key: [u8; 89] = number(&entry.key()?)?;
                let id = number(&key[49..81])?;
                let document = Uid::from_be_bytes(number(&key[81..])?);
                if self.active_document(&id)? != Some(document)
                    || base.active_document(&id)? == Some(document)
                {
                    continue;
                }
                let (source, target) = endpoints(&key);
                if self.node(document)?.is_some()
                    && self.node(source)?.is_some()
                    && self.node(target)?.is_some()
                {
                    return Ok(true);
                }
            }
        }
        if self.has_document_link_sources()? {
            for (source, target) in [(Some(uid), None), (None, Some(uid))] {
                let current = self.links_by_uid(source, target, usize::MAX)?;
                let prior = base.links_by_uid(source, target, usize::MAX)?;
                if current.iter().any(|r| !prior.contains(r)) {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    pub(crate) fn active_document(&self, id: &[u8; 32]) -> Result<Option<Uid>> {
        self.corpus_version(ACTIVE_DOCUMENT, id)?
            .map(|raw| number(&raw).map(Uid::from_be_bytes))
            .transpose()
    }

    fn posting_visible(
        &self,
        key: &[u8; 89],
        visible: &RoaringTreemap,
        active: &mut BTreeMap<[u8; 32], Option<Uid>>,
    ) -> Result<bool> {
        let doc = Uid::from_be_bytes(number(&key[81..])?);
        let (source, target) = endpoints(key);
        if !visible.contains(doc) || !visible.contains(source) || !visible.contains(target) {
            return Ok(false);
        }
        let id = number(&key[49..81])?;
        let live = match active.entry(id) {
            std::collections::btree_map::Entry::Occupied(entry) => *entry.get(),
            std::collections::btree_map::Entry::Vacant(entry) => {
                *entry.insert(self.active_document(&id)?)
            }
        };
        Ok(live == Some(doc))
    }

    fn relations_in(
        &self,
        prefix: &[u8],
        visible: &RoaringTreemap,
        limit: usize,
    ) -> Result<Vec<CorpusRelation>> {
        if limit == 0 {
            return Ok(vec![]);
        }
        let mut rows = Vec::new();
        self.visit_relation_groups(prefix, visible, |row, subject_complete| {
            rows.extend(row);
            // OUT is ordered by subject, then predicate digest. Finish the last
            // subject before applying the public lexical order and result limit.
            Ok(!(prefix[0] == OUT && subject_complete && rows.len() >= limit))
        })?;
        rows.sort_unstable_by(|a, b| {
            (a.subject_uid, &a.predicate, a.object_uid).cmp(&(
                b.subject_uid,
                &b.predicate,
                b.object_uid,
            ))
        });
        rows.truncate(limit);
        Ok(rows)
    }

    // Stream one group per edge. A group can have no visible, active sources.
    // Returning false stops the scan without loading the remainder of an adjacency list.
    fn visit_relation_groups(
        &self,
        prefix: &[u8],
        visible: &RoaringTreemap,
        mut visit: impl FnMut(Option<CorpusRelation>, bool) -> Result<bool>,
    ) -> Result<()> {
        let mut group = Vec::new();
        let mut last_edge: Option<[u8; 49]> = None;
        let mut active = BTreeMap::new();
        for entry in self.inner.prefix(&self.keys[CORPUS], prefix) {
            let (key, bytes) = entry.into_inner()?;
            let key: [u8; 89] = number(&key)?;
            let edge: [u8; 49] = number(&key[..49])?;
            if let Some(last) = last_edge
                && last != edge
            {
                let row = (!group.is_empty()).then(|| combine(&mut group));
                if !visit(row, last[1..9] != edge[1..9])? {
                    return Ok(());
                }
            }
            last_edge = Some(edge);
            if !self.posting_visible(&key, visible, &mut active)? {
                continue;
            }
            let record = if prefix[0] == OUT {
                bytes
            } else {
                self.inner
                    .get(&self.keys[CORPUS], bytes)?
                    .ok_or(Error::Corrupt("missing corpus forward posting"))?
            };
            group.push(rkyv::from_bytes::<CorpusRelation, ArchiveError>(&aligned(
                &record,
            ))?);
        }
        if !group.is_empty() {
            visit(Some(combine(&mut group)), true)?;
        }
        Ok(())
    }

    // Traversals and Boolean patterns need only UIDs, so read posting keys, never
    // the serialized entity names, citation excerpts or the original document.
    fn projected_uids(&self, prefix: &[u8], visible: &RoaringTreemap) -> Result<RoaringTreemap> {
        let mut result = RoaringTreemap::new();
        let mut active = BTreeMap::new();
        for entry in self.inner.prefix(&self.keys[CORPUS], prefix) {
            let key: [u8; 89] = number(&entry.key()?)?;
            let (source, target) = endpoints(&key);
            let uid = if prefix[0] == OUT { target } else { source };
            if !result.contains(uid) && self.posting_visible(&key, visible, &mut active)? {
                result.insert(uid);
            }
        }
        Ok(result)
    }

    pub fn corpus_relations(
        &self,
        subject: Option<Uid>,
        limit: usize,
    ) -> Result<Vec<CorpusRelation>> {
        let mask = self.read_visibility()?;
        let prefix = subject.map_or_else(|| vec![OUT], |uid| incident_prefix(OUT, uid, None));
        let mut rows = self.relations_in(&prefix, &mask.bitmap, limit)?;
        rows.extend(self.links_by_uid(subject, None, limit)?);
        rows.sort_unstable_by(|a, b| {
            (a.subject_uid, &a.predicate, a.object_uid).cmp(&(
                b.subject_uid,
                &b.predicate,
                b.object_uid,
            ))
        });
        rows.truncate(limit);
        Ok(rows)
    }

    /// Returns the active, authorized documentary evidence for one exact edge in this view.
    pub fn corpus_edge_sources(
        &self,
        source: Uid,
        predicate: &str,
        target: Uid,
    ) -> Result<Vec<CorpusCitation>> {
        let visible = self.read_visibility()?;
        let predicate = crate::text::canonical_label(predicate);
        if predicate == DOCUMENT_LINK_PREDICATE
            && let Some(link) = self.links_by_uid(Some(source), Some(target), 1)?.pop()
        {
            return Ok(link.sources);
        }
        let mut prefix = incident_prefix(OUT, source, Some(&predicate));
        prefix.extend_from_slice(&target.to_be_bytes());
        Ok(self
            .relations_in(&prefix, &visible.bitmap, 1)?
            .pop()
            .map_or_else(Vec::new, |r| r.sources))
    }

    pub(crate) fn projected_neighbors(
        &self,
        uid: Uid,
        predicate: &str,
        direction: Direction,
        visible: &RoaringTreemap,
    ) -> Result<RoaringTreemap> {
        let mut neighbors = RoaringTreemap::new();
        for tag in directions(direction) {
            if predicate == DOCUMENT_LINK_PREDICATE {
                let rows = if *tag == OUT {
                    self.links_by_uid(Some(uid), None, usize::MAX)?
                } else {
                    self.links_by_uid(None, Some(uid), usize::MAX)?
                };
                neighbors.extend(rows.into_iter().map(|r| {
                    if *tag == OUT {
                        r.object_uid
                    } else {
                        r.subject_uid
                    }
                }));
            }
            neighbors |=
                self.projected_uids(&incident_prefix(*tag, uid, Some(predicate)), visible)?;
        }
        Ok(neighbors)
    }

    pub(crate) fn projected_sources(
        &self,
        predicate: &str,
        visible: &RoaringTreemap,
    ) -> Result<RoaringTreemap> {
        let mut result = self.projected_uids(&predicate_prefix(predicate), visible)?;
        if predicate == DOCUMENT_LINK_PREDICATE {
            result.extend(
                self.document_links(None, None, usize::MAX)?
                    .into_iter()
                    .map(|r| r.subject_uid),
            );
        }
        Ok(result)
    }

    fn visit_incident(
        &self,
        uid: Uid,
        predicate: Option<&str>,
        direction: Direction,
        visible: &RoaringTreemap,
        mut visit: impl FnMut(Uid, CorpusRelation),
    ) -> Result<()> {
        if !visible.contains(uid) {
            return Ok(());
        }
        for &tag in directions(direction) {
            if predicate.is_none_or(|p| p == DOCUMENT_LINK_PREDICATE) {
                let rows = if tag == OUT {
                    self.links_by_uid(Some(uid), None, usize::MAX)?
                } else {
                    self.links_by_uid(None, Some(uid), usize::MAX)?
                };
                for rel in rows {
                    visit(
                        if tag == OUT {
                            rel.object_uid
                        } else {
                            rel.subject_uid
                        },
                        rel,
                    );
                }
            }
            for rel in
                self.relations_in(&incident_prefix(tag, uid, predicate), visible, usize::MAX)?
            {
                visit(
                    if tag == OUT {
                        rel.object_uid
                    } else {
                        rel.subject_uid
                    },
                    rel,
                );
            }
        }
        Ok(())
    }

    pub fn corpus_traverse(
        &self,
        start: Uid,
        predicate: Option<&str>,
        hops: usize,
        direction: Direction,
    ) -> Result<Vec<CorpusRelation>> {
        let canonical = predicate.map(crate::text::canonical_label);
        let predicate = canonical.as_deref();
        let visible = self.read_visibility()?;
        let mut frontier = vec![start];
        let mut visited = BTreeSet::from([start]);
        let mut reached = BTreeMap::new();
        for _ in 0..hops {
            let mut next = Vec::new();
            for uid in frontier {
                self.visit_incident(uid, predicate, direction, &visible.bitmap, |other, row| {
                    reached.entry(row.identity()).or_insert(row);
                    if visited.insert(other) {
                        next.push(other);
                    }
                })?;
            }
            if next.is_empty() {
                break;
            }
            frontier = next;
        }
        Ok(reached.into_values().collect())
    }

    /// G5: the relations within `hops` of `start`, each with its distance (1 for an edge of
    /// `start` itself, then one more per step). The order is declared and does not depend on
    /// UIDs, so two vaults with the same content answer in the same order: distance, then
    /// subject (kind, name), predicate, object (kind, name); UIDs only break a tie between two
    /// entities with the same kind and name.
    pub fn corpus_traverse_by_distance(
        &self,
        start: Uid,
        predicate: Option<&str>,
        hops: usize,
        direction: Direction,
    ) -> Result<Vec<(usize, CorpusRelation)>> {
        let canonical = predicate.map(crate::text::canonical_label);
        let predicate = canonical.as_deref();
        let visible = self.read_visibility()?;
        let mut frontier = vec![start];
        let mut visited = BTreeSet::from([start]);
        let mut reached = BTreeMap::new();
        for distance in 1..=hops {
            let mut next = Vec::new();
            for uid in frontier {
                self.visit_incident(uid, predicate, direction, &visible.bitmap, |other, row| {
                    reached.entry(row.identity()).or_insert((distance, row));
                    if visited.insert(other) {
                        next.push(other);
                    }
                })?;
            }
            if next.is_empty() {
                break;
            }
            frontier = next;
        }
        let mut rows: Vec<_> = reached.into_values().collect();
        rows.sort_by(|(da, a), (db, b)| {
            (da, &a.subject.kind, &a.subject.name, &a.predicate)
                .cmp(&(db, &b.subject.kind, &b.subject.name, &b.predicate))
                .then_with(|| {
                    (&a.object.kind, &a.object.name).cmp(&(&b.object.kind, &b.object.name))
                })
                .then_with(|| (a.subject_uid, a.object_uid).cmp(&(b.subject_uid, b.object_uid)))
        });
        Ok(rows)
    }
}

fn directions(direction: Direction) -> &'static [u8] {
    match direction {
        Direction::Forward => &[OUT],
        Direction::Reverse => &[IN],
        Direction::Both => &[OUT, IN],
    }
}

fn endpoints(key: &[u8; 89]) -> (Uid, Uid) {
    // All offsets are within a fixed-size key already checked by the caller.
    let uid = |at| Uid::from_be_bytes(key[at..at + 8].try_into().unwrap());
    match key[0] {
        OUT => (uid(1), uid(41)),
        IN => (uid(41), uid(1)),
        _ => (uid(33), uid(41)),
    }
}

// The legacy view grouped claims in document-key order. Preserve both the chosen
// entity spelling and citation order when equivalent spellings occur in multiple files.
fn combine(group: &mut Vec<CorpusRelation>) -> CorpusRelation {
    group.sort_unstable_by(|a, b| a.sources[0].key.cmp(&b.sources[0].key));
    let mut iter = group.drain(..);
    let mut row = iter.next().expect("nonempty relation group");
    for support in iter {
        row.sources.extend(support.sources);
    }
    row
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Claim, CorpusInput, Segment, Vault, Windowed};
    use arco_proto::{AccessRing, Pattern};

    #[test]
    fn legacy_predicates_keep_the_archived_spelling_until_explicit_reimport() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
        let submitted = "J\u{30c}  Ora";
        let v1_spelling = "j\u{30c} ora";
        let stored_nfc = "ǰ ora";
        let input = || CorpusInput {
            key: "drawing".into(),
            title: "Drawing".into(),
            original: b"original".to_vec(),
            ring: AccessRing::Public,
            scope: 0,
            segments: vec![Segment {
                location: SourceLocation::Page(1),
                text: "two parts".into(),
            }],
            claims: vec![Claim {
                subject: Entity {
                    kind: "part".into(),
                    name: "A".into(),
                },
                predicate: submitted.into(),
                object: Entity {
                    kind: "part".into(),
                    name: "B".into(),
                },
                segment: 0,
            }],
        };
        let (mut doc, _) = vault.import_document(0, input()).unwrap();
        let child = vault.fork(0, "archive", "pin the old predicate").unwrap();
        let snapshot = vault.db.snapshot();
        let key = snapshot
            .prefix(&vault.keys[CORPUS], [DOCUMENT])
            .next()
            .unwrap()
            .key()
            .unwrap();
        let version = number(&key).unwrap();
        let (source, target) = (doc.claims[0].subject_uid, doc.claims[0].object_uid);
        // Recreate v1 exactly, including its non-NFC posting digest and active watermark.
        let mut batch = vault.db.batch();
        for key in posting_keys(source, submitted, target, &version, doc.uid) {
            batch.remove(&vault.keys[CORPUS], key);
        }
        doc.claims[0].predicate = v1_spelling.into();
        batch.insert(
            &vault.keys[CORPUS],
            &key[..],
            rkyv::to_bytes::<ArchiveError>(&doc).unwrap().as_ref(),
        );
        stage_document(&mut batch, &vault.keys, &version, &doc).unwrap();
        batch.remove(&vault.keys[META], INDEX_HEAD);
        batch.insert(
            &vault.keys[META],
            LEGACY_INDEX_HEAD,
            crate::counter::<8>(&snapshot, &vault.keys, crate::HEAD).unwrap(),
        );
        batch.commit().unwrap();
        drop(snapshot);
        drop(vault);

        let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
        let (updated, written) = vault.import_document(0, input()).unwrap();
        assert!(written);
        assert!(updated.revision > doc.revision);
        assert_eq!(updated.claims[0].predicate, submitted);
        assert!(!vault.import_document(0, input()).unwrap().1);
        drop(vault);
        let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
        for view in [
            vault.snapshot_on(0, Some(doc.revision)).unwrap(),
            vault.snapshot_on(child.branch_id, None).unwrap(),
        ] {
            let rows = view.corpus_relations(None, 10).unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].predicate, stored_nfc);
            let paths = crate::EvidenceView::load(&view)
                .unwrap()
                .paths(doc.uid, 0, 1)
                .unwrap();
            assert_eq!(paths[0].anchor.predicate, stored_nfc);
            assert_eq!(paths[0].anchor.sources[0].citation.document, doc.uid);
            for name in [v1_spelling, stored_nfc] {
                assert_eq!(
                    view.corpus_edge_sources(source, name, target).unwrap()[0].document,
                    doc.uid
                );
            }
            assert!(
                view.corpus_edge_sources(source, submitted, target)
                    .unwrap()
                    .is_empty()
            );
        }
        let view = vault.snapshot().unwrap();
        assert_eq!(
            view.corpus_edge_sources(source, submitted, target).unwrap()[0].document,
            updated.uid
        );
        assert!(
            view.corpus_edge_sources(source, stored_nfc, target)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn opening_legacy_data_rebuilds_retained_versions_without_changing_heads() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
        let mut input = CorpusInput {
            key: "drawing".into(),
            title: "Drawing".into(),
            original: vec![],
            ring: AccessRing::Public,
            scope: 0,
            segments: vec![Segment {
                location: SourceLocation::Page(1),
                text: "one".into(),
            }],
            claims: vec![Claim {
                subject: Entity {
                    kind: "component".into(),
                    name: "a".into(),
                },
                predicate: "connects".into(),
                object: Entity {
                    kind: "component".into(),
                    name: "b".into(),
                },
                segment: 0,
            }],
        };
        let (first, _) = vault.import_document(0, input).unwrap();
        let child = vault
            .fork(0, "drawing", "pinned before revision")
            .unwrap()
            .branch_id;
        input = CorpusInput {
            key: "drawing".into(),
            title: "Drawing".into(),
            original: vec![],
            ring: AccessRing::Public,
            scope: 0,
            segments: vec![],
            claims: vec![],
        };
        vault.import_document(0, input).unwrap();
        let head = vault.snapshot().unwrap().revision();
        // Simulate a previous engine that wrote newer documents after a downgrade.
        let mut batch = vault.db.batch();
        for tag in [ACTIVE_DOCUMENT, OUT, IN, PREDICATE] {
            for entry in vault.db.snapshot().prefix(&vault.keys[CORPUS], [tag]) {
                batch.remove(&vault.keys[CORPUS], entry.key().unwrap());
            }
        }
        batch.remove(&vault.keys[META], LEGACY_INDEX_HEAD);
        batch.remove(&vault.keys[META], INDEX_HEAD);
        batch.commit().unwrap();
        drop(vault);
        let reopened = Vault::open(dir.path(), PersistMode::Buffer).unwrap();
        reopened
            .prune_window(
                0,
                Windowed {
                    keep_last_revs: 1,
                    keep_duration_ms: 0,
                },
            )
            .unwrap();
        let current = reopened.snapshot().unwrap();
        assert_eq!(current.revision(), head);
        assert!(current.corpus_relations(None, 10).unwrap().is_empty());
        for old in [
            reopened.snapshot_on(0, Some(first.revision)).unwrap(),
            reopened.snapshot_on(child, None).unwrap(),
        ] {
            let row = old.corpus_relations(None, 10).unwrap().remove(0);
            assert_eq!(row.sources[0].document, first.uid);
            assert_eq!(row.sources[0].revision, first.revision);
            assert!(
                old.pattern_intersect(&Pattern::Predicate("connects".into()))
                    .unwrap()
                    .contains(row.subject_uid)
            );
        }
    }
}
