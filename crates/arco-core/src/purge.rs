//! Remove one corpus document from a vault for good: every version in every branch, its
//! original and normalized text, its passages and search index, its relations and links,
//! and the entities only it named. Afterwards no head, no historical revision and no
//! export can return its content, and compaction removes the bytes from the tables.
//!
//! The purge rewrites history instead of adding a revision: the document is read as if it
//! had never been imported. Identifiers are numbers and stay out of reach: an ACL bitmap or
//! a change-journal row that named a purged node is rewritten without it, so no reader
//! meets a node that no longer exists.

use std::collections::BTreeSet;
use std::time::Instant;

use arco_proto::{EdgeMeta, NodeEnvelope, Uid};
use fjall::{PersistMode, Readable};
use serde::Serialize;

use crate::corpus::{DOCUMENT, DOCUMENT_INDEX, ENTITY};
use crate::document_links::{ALIAS, MENTION, RECORD, SOURCE};
use crate::evidence::CitationRecord;
use crate::projection::{ACTIVE_DOCUMENT, IN, OUT, PREDICATE};
use crate::search::DocumentIndex;
use crate::storage::{ACL, BLOBS, CORPUS, EDGES, NODES, PACKED, TEXT, bitmap_bytes};
use crate::{ArchiveError, CorpusDocument, Error, Result, Vault, aligned};

const VECTORS: &str = "ks_passage_vectors_v1";

#[derive(Debug, Default, Clone, Serialize, PartialEq, Eq)]
pub struct PurgeReport {
    /// The key, when one was asked; empty for a list.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub key: String,
    /// The keys of a list, without repetitions; empty for one key.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<String>,
    /// Document nodes removed: one per import of the key, in every branch.
    pub documents: u64,
    /// Corpus document versions removed (an import, plus each merge that copied it).
    pub versions: u64,
    /// Entities named only by this document, removed with it.
    pub entities: u64,
    /// Entities also named by other documents, left in place.
    pub kept_entities: u64,
    /// Originals and normalized texts removed (shared ones are kept).
    pub originals: u64,
    pub texts: u64,
    /// Passage vectors removed from the semantic cache.
    pub vectors: u64,
    /// All rows removed or rewritten, every keyspace included.
    pub rows: u64,
    pub millis: u64,
}

impl Vault {
    /// Purge a document key from every branch and revision. Requires that no native edge
    /// touches or cites one of its versions: those edges must be removed first.
    pub fn purge_document(&self, key: &str) -> Result<PurgeReport> {
        let mut report = self.purge(&BTreeSet::from([key]))?;
        report.key = key.into();
        Ok(report)
    }

    /// Purge several keys at once: one atomic write and one compaction, however many they
    /// are. All or nothing: an unknown key or a native edge on one of them refuses the whole
    /// list, and an interrupted purge leaves no document half removed.
    pub fn purge_documents(&self, keys: &[String]) -> Result<PurgeReport> {
        let keys: BTreeSet<&str> = keys.iter().map(String::as_str).collect();
        if keys.is_empty() {
            return Err(Error::Invalid("no document key to purge"));
        }
        let mut report = self.purge(&keys)?;
        report.keys = keys.into_iter().map(String::from).collect();
        Ok(report)
    }

    fn purge(&self, keys: &BTreeSet<&str>) -> Result<PurgeReport> {
        let start = Instant::now();
        let mut turn = self.writer.lock()?;
        // The packer moves originals between keyspaces from its own snapshot: keep it out.
        let _packing = self
            .pack_state
            .lock()
            .map_err(|_| Error::Corrupt("packing state lock poisoned"))?;
        let snapshot = self.db.snapshot();
        let corpus = &self.keys[CORPUS];
        let key_ids: BTreeSet<[u8; 32]> = keys
            .iter()
            .map(|key| *blake3::hash(key.as_bytes()).as_bytes())
            .collect();
        // Rows of a document carry the digest of its key at bytes 9..41.
        let asked = |digest: Option<&[u8]>| {
            digest
                .and_then(|digest| <[u8; 32]>::try_from(digest).ok())
                .filter(|digest| key_ids.contains(digest))
        };
        let mut found = BTreeSet::<[u8; 32]>::new();
        let mut batch = self.db.batch().durability(Some(self.durability));
        let mut report = PurgeReport::default();

        // 1. Every version of the keys in every branch, and what they named.
        let (mut documents, mut named) = (BTreeSet::<Uid>::new(), BTreeSet::<Uid>::new());
        let mut passages = BTreeSet::<[u8; 32]>::new();
        let mut others = BTreeSet::<Uid>::new();
        for entry in snapshot.prefix(corpus, [DOCUMENT]) {
            let (row, value) = entry.into_inner()?;
            let document = rkyv::from_bytes::<CorpusDocument, ArchiveError>(&aligned(&value))?;
            let subject = crate::fields::subject(&snapshot, &self.keys, document.uid)?;
            let Some(key_id) = asked(row.get(9..41)) else {
                for claim in &document.claims {
                    others.extend([claim.subject_uid, claim.object_uid]);
                }
                others.extend(subject);
                continue;
            };
            found.insert(key_id);
            documents.insert(document.uid);
            for claim in &document.claims {
                named.extend([claim.subject_uid, claim.object_uid]);
            }
            named.extend(subject);
            for segment in &document.segments {
                passages.insert(*blake3::hash(segment.text.as_bytes()).as_bytes());
            }
            report.versions += 1;
        }
        if found.len() != key_ids.len() {
            return Err(Error::Invalid("unknown document key"));
        }
        for tag in [DOCUMENT, DOCUMENT_INDEX, ACTIVE_DOCUMENT] {
            for entry in snapshot.prefix(corpus, [tag]) {
                let (row, value) = entry.into_inner()?;
                if asked(row.get(9..41)).is_none() {
                    continue;
                }
                if tag == DOCUMENT_INDEX {
                    let index = rkyv::from_bytes::<DocumentIndex, ArchiveError>(&aligned(&value))?;
                    for text in index.passage_texts() {
                        passages.insert(*blake3::hash(text.as_bytes()).as_bytes());
                    }
                }
                batch.remove(corpus, row.to_vec());
                report.rows += 1;
            }
        }

        // 2. Native edges reach a node through its UID: refuse rather than leave them dangling.
        let mut linked = BTreeSet::<Uid>::new();
        for entry in snapshot.iter(&self.keys[EDGES]) {
            let (row, value) = entry.into_inner()?;
            let endpoints = [&row[12..20], &row[20..28]]
                .map(|bytes| Uid::from_be_bytes(bytes.try_into().unwrap_or_default()));
            let edge = rkyv::from_bytes::<EdgeMeta, ArchiveError>(&aligned(&value))?;
            let cited = CitationRecord::decode(&edge.attrs_json)?.map(|citation| citation.document);
            if endpoints
                .iter()
                .chain(&cited)
                .any(|uid| documents.contains(uid))
            {
                return Err(Error::Invalid(
                    "a native edge touches or cites this document: remove it before the purge",
                ));
            }
            linked.extend(endpoints);
        }

        // 3. Entities: only those created by the corpus and named by no other document or edge.
        let mut entities = BTreeSet::<Uid>::new();
        for entry in snapshot.prefix(corpus, [ENTITY]) {
            let (row, value) = entry.into_inner()?;
            let uid = Uid::from_be_bytes(crate::number(&value)?);
            if !named.contains(&uid) || documents.contains(&uid) {
                continue;
            }
            if others.contains(&uid) || linked.contains(&uid) {
                continue;
            }
            entities.insert(uid);
            batch.remove(corpus, row.to_vec());
            report.rows += 1;
        }
        let candidates = named.difference(&documents).count() as u64;
        report.documents = documents.len() as u64;
        report.entities = entities.len() as u64;
        report.kept_entities = candidates - report.entities;
        let purged: BTreeSet<Uid> = documents.union(&entities).copied().collect();

        // 4. Node versions; an original or text is removed unless a remaining node keeps it.
        let (mut originals, mut texts) = (BTreeSet::new(), BTreeSet::new());
        let (mut kept_originals, mut kept_texts) = (BTreeSet::new(), BTreeSet::new());
        for entry in snapshot.iter(&self.keys[NODES]) {
            let (row, value) = entry.into_inner()?;
            let uid = Uid::from_be_bytes(crate::number(&row[8..16])?);
            let node = rkyv::from_bytes::<NodeEnvelope, ArchiveError>(&aligned(&value))?;
            if purged.contains(&uid) {
                originals.insert(node.raw_blob_id);
                texts.extend(node.norm_text_id);
                batch.remove(&self.keys[NODES], row.to_vec());
                report.rows += 1;
            } else if !node.is_deleted {
                kept_originals.insert(node.raw_blob_id);
                kept_texts.extend(node.norm_text_id);
            }
        }
        for id in originals.difference(&kept_originals) {
            for space in [BLOBS, PACKED] {
                if snapshot.contains_key(&self.keys[space], id)? {
                    batch.remove(&self.keys[space], id.to_vec());
                    report.rows += 1;
                }
            }
            report.originals += 1;
        }
        for id in texts.difference(&kept_texts) {
            batch.remove(&self.keys[TEXT], id.to_vec());
            report.texts += 1;
            report.rows += 1;
        }

        // 5. Relations, link records and link postings of the key's versions.
        for tag in [OUT, IN, PREDICATE] {
            for entry in snapshot.prefix(corpus, [tag]) {
                let row = entry.key()?;
                let document = Uid::from_be_bytes(crate::number(&row[row.len() - 8..])?);
                if documents.contains(&document) {
                    batch.remove(corpus, row.to_vec());
                    report.rows += 1;
                }
            }
        }
        for uid in &documents {
            for tag in [RECORD, SOURCE] {
                let row = [&[tag][..], &uid.to_be_bytes()].concat();
                if snapshot.contains_key(corpus, &row)? {
                    batch.remove(corpus, row);
                    report.rows += 1;
                }
            }
        }
        for tag in [ALIAS, MENTION] {
            for entry in snapshot.prefix(corpus, [tag]) {
                let row = entry.key()?;
                if asked(row.len().checked_sub(32).map(|at| &row[at..])).is_some() {
                    batch.remove(corpus, row.to_vec());
                    report.rows += 1;
                }
            }
        }

        // Subjects and fields of the key's versions.
        for row in crate::fields::purge_rows(&snapshot, &self.keys, &documents)? {
            batch.remove(corpus, row);
            report.rows += 1;
        }

        // 6. Visibility series: the UIDs leave every patch and checkpoint of every revision.
        let scrub: roaring::RoaringTreemap = purged.iter().copied().collect();
        for entry in snapshot.prefix(&self.keys[ACL], [1]) {
            let (row, value) = entry.into_inner()?;
            let (checkpoint, mut patch) = crate::history::decode_posting_patch(&value)?;
            if patch.added.is_disjoint(&scrub) && patch.removed.is_disjoint(&scrub) {
                continue;
            }
            patch.added -= &scrub;
            patch.removed -= &scrub;
            let encoded = arco_proto::PostingPatch {
                is_branch_checkpoint: checkpoint,
                added_bytes: bitmap_bytes(&patch.added)?,
                removed_bytes: bitmap_bytes(&patch.removed)?,
            };
            batch.insert(
                &self.keys[ACL],
                row.to_vec(),
                rkyv::to_bytes::<ArchiveError>(&encoded)?.to_vec(),
            );
            report.rows += 1;
        }
        report.rows += crate::change_log::scrub_nodes(&snapshot, &mut batch, &self.keys, &purged)?;

        // 7. The sequence numbers the key took, in every branch: the number stays used.
        for entry in snapshot.prefix(corpus, [crate::sequence::SEQUENCE_ENTRY]) {
            let (row, value) = entry.into_inner()?;
            if std::str::from_utf8(&value).is_ok_and(|key| keys.contains(key)) {
                batch.remove(corpus, row.to_vec());
                report.rows += 1;
            }
        }

        // 8. Passage vectors are keyed by model and text digest.
        let vectors = self
            .db
            .keyspace_exists(VECTORS)
            .then(|| self.db.keyspace(VECTORS, Default::default))
            .transpose()?;
        if let Some(vectors) = &vectors {
            for entry in snapshot.iter(vectors) {
                let row = entry.key()?;
                if row.len() == 64 && passages.contains(&row[32..]) {
                    batch.remove(vectors, row.to_vec());
                    report.vectors += 1;
                    report.rows += 1;
                }
            }
        }

        // In the same transaction: nobody sees the removal with the old mark.
        batch.insert(
            &self.keys[crate::storage::META],
            crate::vault::PURGES,
            self.next_purges()?.to_be_bytes(),
        );
        batch.commit()?;
        drop(snapshot);
        self.visibility.clear();
        self.series.clear();
        self.active_cache.clear();
        turn.hints.clear();
        // Rewrite the tables so the removed values leave the files, not only the index.
        for keyspace in self.keys.values().chain(&vectors) {
            keyspace.rotate_memtable_and_wait()?;
        }
        self.db.persist(PersistMode::SyncAll)?;
        for name in [
            NODES,
            CORPUS,
            TEXT,
            BLOBS,
            PACKED,
            ACL,
            crate::storage::META,
        ] {
            self.keys[name].major_compact()?;
        }
        if let Some(vectors) = &vectors {
            vectors.major_compact()?;
        }
        report.millis = start.elapsed().as_millis() as u64;
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use arco_proto::{AccessRing, EpistemicStatus, Pattern};
    use fjall::PersistMode;

    use crate::{Claim, CorpusInput, Entity, MAIN, SearchIndex, Segment, SourceLocation, Vault};

    const SECRET: &str = "zq7Wm4Kx9Rb2Tf8Hp3Nv";

    fn note(key: &str, text: &str, person: &str) -> CorpusInput {
        CorpusInput {
            key: key.into(),
            title: format!("titolo {key}"),
            original: text.as_bytes().to_vec(),
            ring: AccessRing::Public,
            scope: 0,
            segments: vec![Segment {
                location: SourceLocation::Lines { first: 1, last: 1 },
                text: text.into(),
            }],
            claims: vec![Claim {
                subject: Entity {
                    kind: "persona".into(),
                    name: person.into(),
                },
                predicate: "vive a".into(),
                object: Entity {
                    kind: "luogo".into(),
                    name: "Roma".into(),
                },
                segment: 0,
            }],
        }
    }

    fn noise(len: usize) -> Vec<u8> {
        let mut bytes = vec![0; len];
        blake3::Hasher::new()
            .update(b"rumore")
            .finalize_xof()
            .fill(&mut bytes);
        bytes
    }

    fn on_disk(folder: &Path, needle: &[u8]) -> Vec<String> {
        let mut found = Vec::new();
        let mut stack = vec![folder.to_path_buf()];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.file_name().is_some_and(|name| name == "lock") {
                    // Held open by Fjall while the vault is in use; it holds no data.
                    continue;
                } else if std::fs::read(&path)
                    .unwrap()
                    .windows(needle.len())
                    .any(|window| window == needle)
                {
                    found.push(path.display().to_string());
                }
            }
        }
        found
    }

    #[test]
    fn a_list_is_purged_together_or_not_at_all() {
        let folder = tempfile::tempdir().unwrap();
        let vault = Vault::open(folder.path(), PersistMode::SyncAll).unwrap();
        for (key, person) in [("uno", SECRET), ("due", SECRET), ("resta", "Marco")] {
            vault
                .import_document(MAIN, note(key, &format!("testo di {key} {person}"), person))
                .unwrap();
        }
        let list = |keys: &[&str]| keys.iter().map(|k| k.to_string()).collect::<Vec<_>>();
        let count = || {
            let head = vault.snapshot_on(MAIN, None).unwrap();
            head.corpus_documents().unwrap().len()
        };

        // One unknown key, or nothing to purge: nothing is removed.
        assert!(vault.purge_documents(&list(&["uno", "manca"])).is_err());
        assert!(vault.purge_documents(&[]).is_err());
        assert_eq!(count(), 3);

        // The person named only by the two purged notes goes with them.
        let report = vault
            .purge_documents(&list(&["due", "uno", "due"]))
            .unwrap();
        assert_eq!(report.keys, list(&["due", "uno"]));
        assert!(report.key.is_empty());
        assert_eq!(
            (report.documents, report.entities, report.kept_entities),
            (2, 1, 1)
        );
        assert_eq!(count(), 1);
        assert!(vault.verify_storage().unwrap().ok);
        drop(vault);
        let residue = on_disk(folder.path(), SECRET.as_bytes());
        assert!(
            residue.iter().all(|path| path.ends_with(".jnl")),
            "{residue:?}"
        );
    }

    #[test]
    fn a_purged_document_is_gone_from_every_revision_branch_and_file() {
        let folder = tempfile::tempdir().unwrap();
        let vault = Vault::open(folder.path(), PersistMode::SyncAll).unwrap();
        let person = format!("Persona {SECRET}");
        // A large original that does not compress goes to a blob file as it is.
        let mut large = note("nota", &format!("prima {SECRET} uno"), &person);
        large.original = [SECRET.as_bytes(), &noise(4096)].concat();
        let (first, _) = vault.import_document(MAIN, large).unwrap();
        let old = first.revision;
        vault
            .import_document(MAIN, note("altra", "Marco vive a Roma", "Marco"))
            .unwrap();
        let branch = vault.fork(MAIN, "lavoro", "prova").unwrap().branch_id;
        vault
            .import_document(
                branch,
                note("nota", &format!("seconda {SECRET} due"), &person),
            )
            .unwrap();
        vault.merge(branch).unwrap();
        let packed = vault
            .pack_originals(crate::codec::Codec::Brotli { quality: 5 }, 1000, 1 << 20)
            .unwrap();
        assert!(packed.stored >= 1, "{packed:?}");
        vault.flush().unwrap();
        assert!(!on_disk(folder.path(), SECRET.as_bytes()).is_empty());

        assert_eq!(vault.purges().unwrap(), 0);
        let revision = vault.snapshot_on(MAIN, None).unwrap().revision();
        let report = vault.purge_document("nota").unwrap();
        // The mark changes, the revision does not.
        let purges = vault.purges().unwrap();
        assert!(purges > 0);
        assert_eq!(vault.snapshot_on(MAIN, None).unwrap().revision(), revision);
        assert_eq!(
            (report.documents, report.entities, report.kept_entities),
            (2, 1, 1)
        );
        assert!(report.versions >= 3, "{report:?}");
        assert!(vault.purge_document("nota").is_err());
        assert_eq!(vault.purges().unwrap(), purges);

        for (on, revision) in [(MAIN, Some(old)), (MAIN, None), (branch, None)] {
            let view = vault.snapshot_on(on, revision).unwrap();
            assert!(view.corpus_document_node("nota").unwrap().is_none());
            assert!(view.node(first.uid).unwrap().is_none());
            assert!(view.original(first.uid).unwrap().is_none());
            assert!(view.search_node_text(SECRET, 10).unwrap().is_empty());
            let keys: Vec<_> = view
                .corpus_documents()
                .unwrap()
                .into_iter()
                .map(|d| d.key)
                .collect();
            assert!(!keys.contains(&"nota".to_string()));
            assert!(
                SearchIndex::build(&view)
                    .unwrap()
                    .search(SECRET, 10)
                    .is_empty()
            );
            for relation in view.corpus_relations(None, 100).unwrap() {
                assert!(!relation.subject.name.contains(SECRET));
            }
            view.pattern_intersect(&Pattern::Status(EpistemicStatus::Extracted))
                .unwrap();
        }
        let head = vault.snapshot_on(MAIN, None).unwrap();
        assert_eq!(head.corpus_documents().unwrap().len(), 1);
        assert_eq!(head.corpus_relations(None, 100).unwrap().len(), 1);
        drop(head);
        assert!(vault.verify_storage().unwrap().ok);

        // The key can be written again, from nothing.
        vault
            .import_document(MAIN, note("nota", "di nuovo", "Marco"))
            .unwrap();
        drop(vault);
        // What compaction cannot reach: the journal until it rotates, and a blob file until
        // enough of it is stale. Rebuilding the vault from its export leaves neither.
        let residue = on_disk(folder.path(), SECRET.as_bytes());
        eprintln!("residuo: {residue:?}");
        assert!(
            residue
                .iter()
                .all(|path| path.ends_with(".jnl") || path.contains("blobs")),
            "{residue:?}"
        );
    }
}
