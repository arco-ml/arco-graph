//! Explicit documentary references. Immutable postings name candidates. The existing
//! branch-versioned active document pointer and reader ACLs select the endpoints at read time.
//! Publishing a destination never parses or writes its earlier sources.
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use arco_proto::{BranchId, RevSeq, Uid};
use fjall::{OwnedWriteBatch, Readable};
use rkyv::{Archive, Deserialize, Serialize};

use crate::storage::{CORPUS, Keyspaces};
use crate::{
    ArchiveError, CorpusCitation, CorpusDocument, CorpusInput, CorpusRelation, Entity, Error,
    GraphSnapshot, Result, SourceLocation, aligned, number,
};

pub const DOCUMENT_LINK_PREDICATE: &str = "references_document";
pub(crate) const RECORD: u8 = 8; // immutable document UID -> metadata
pub(crate) const ALIAS: u8 = 9; // alias digest -> logical document IDs which have declared it
pub(crate) const MENTION: u8 = 10; // selector digest -> logical source IDs which have cited it
pub(crate) const SOURCE: u8 = 11; // source UID in traversal order -> logical ID
pub(crate) const INDEX_HEAD: &str = "document_reference_v1_head";
type Id = [u8; 32];

#[derive(
    Archive,
    Serialize,
    Deserialize,
    Clone,
    Debug,
    Eq,
    PartialEq,
    Ord,
    PartialOrd,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum DocumentTarget {
    /// A canonical corpus key, including its logical path.
    Key(String),
    /// A fully qualified name supplied by the extractor. Ambiguous names yield no edge.
    Alias(String),
}

#[derive(
    Archive,
    Serialize,
    Deserialize,
    Clone,
    Debug,
    Eq,
    PartialEq,
    Ord,
    PartialOrd,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(deny_unknown_fields)]
pub struct DocumentReference {
    pub target: DocumentTarget,
    pub line: u32,
}

#[derive(
    Archive,
    Serialize,
    Deserialize,
    Clone,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(deny_unknown_fields)]
pub struct DocumentLinkInput {
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub references: Vec<DocumentReference>,
}

impl DocumentLinkInput {
    /// Gives a numbered document's links its number, in the same turn as its key and title. The
    /// links of a Markdown page were computed from the submitted key with `placeholder` where the
    /// key has `{n}`: its alias and the targets resolved from its folder carry it. When the
    /// placeholder is one no link text holds, replacing it equals computing the links from the
    /// final key (R-015, E71).
    pub fn number(&mut self, placeholder: &str, number: &str) {
        for alias in &mut self.aliases {
            *alias = alias.replace(placeholder, number);
        }
        for reference in &mut self.references {
            let (DocumentTarget::Key(name) | DocumentTarget::Alias(name)) = &mut reference.target;
            *name = name.replace(placeholder, number);
        }
    }

    pub(crate) fn prepare(&mut self, input: &CorpusInput) -> Result<()> {
        self.aliases.sort_unstable();
        self.aliases.dedup();
        self.references.sort_unstable();
        self.references.dedup();
        if self.aliases.iter().any(|name| name.trim().is_empty()) {
            return Err(Error::Invalid("empty document alias"));
        }
        if self.references.is_empty() {
            return Ok(());
        }
        let line_count = input.original.iter().filter(|&&byte| byte == b'\n').count()
            + usize::from(!input.original.is_empty() && !input.original.ends_with(b"\n"));
        for reference in &self.references {
            let (DocumentTarget::Key(name) | DocumentTarget::Alias(name)) = &reference.target;
            if name.trim().is_empty() || reference.line == 0 || reference.line as usize > line_count
            {
                return Err(Error::Invalid(
                    "document reference needs a target and a line in the original",
                ));
            }
        }
        Ok(())
    }
}

#[derive(Archive, Serialize, Deserialize, Clone)]
pub(crate) struct LinkRecord {
    key: String,
    uid: Uid,
    branch: BranchId,
    revision: RevSeq,
    pub(crate) links: DocumentLinkInput,
}

fn key_id(key: &str) -> Id {
    *blake3::hash(key.as_bytes()).as_bytes()
}

fn record_key(uid: Uid) -> Vec<u8> {
    [&[RECORD], uid.to_be_bytes().as_slice()].concat()
}

/// Type separation prevents a path and an identically spelled alias from sharing a posting.
fn selector_prefix(target: &DocumentTarget) -> Vec<u8> {
    let (kind, name) = match target {
        DocumentTarget::Key(name) => (0, name),
        DocumentTarget::Alias(name) => (1, name),
    };
    [&[MENTION, kind][..], &key_id(name)].concat()
}

fn alias_prefix(name: &str) -> Vec<u8> {
    [&[ALIAS][..], &key_id(name)].concat()
}

pub(crate) fn stage(
    batch: &mut OwnedWriteBatch,
    keys: &Keyspaces,
    doc: &CorpusDocument,
    links: DocumentLinkInput,
) -> Result<()> {
    let space = &keys[CORPUS];
    let id = key_id(&doc.key);
    for alias in &links.aliases {
        let mut posting = alias_prefix(alias);
        posting.extend_from_slice(&id);
        batch.insert(space, posting, []);
    }
    if !links.references.is_empty() {
        batch.insert(space, [&[SOURCE][..], &doc.uid.to_be_bytes()].concat(), id);
        let mut last = None;
        for reference in &links.references {
            if last == Some(&reference.target) {
                continue;
            }
            last = Some(&reference.target);
            let mut posting = selector_prefix(&reference.target);
            posting.extend_from_slice(&id);
            batch.insert(space, posting, []);
        }
    }
    let record = LinkRecord {
        key: doc.key.clone(),
        uid: doc.uid,
        branch: doc.branch,
        revision: doc.revision,
        links,
    };
    batch.insert(
        space,
        record_key(doc.uid),
        rkyv::to_bytes::<ArchiveError>(&record)?.as_ref(),
    );
    Ok(())
}

pub(crate) fn has_record(snapshot: &fjall::Snapshot, keys: &Keyspaces, uid: Uid) -> Result<bool> {
    Ok(snapshot.contains_key(&keys[CORPUS], record_key(uid))?)
}

impl GraphSnapshot<'_> {
    pub(crate) fn has_document_link_sources(&self) -> Result<bool> {
        Ok(self
            .inner
            .prefix(&self.keys[CORPUS], [SOURCE])
            .next()
            .map(|e| e.key())
            .transpose()?
            .is_some())
    }

    pub(crate) fn link_record(&self, uid: Uid) -> Result<Option<LinkRecord>> {
        self.inner
            .get(&self.keys[CORPUS], record_key(uid))?
            .map(|bytes| {
                rkyv::from_bytes::<LinkRecord, ArchiveError>(&aligned(&bytes)).map_err(Error::from)
            })
            .transpose()
    }

    /// The aliases and references a visible document version was written with (K3b export).
    pub fn document_link_input(&self, document: Uid) -> Result<Option<DocumentLinkInput>> {
        if self.node(document)?.is_none() {
            return Ok(None);
        }
        Ok(self.link_record(document)?.map(|record| record.links))
    }

    /// Visible, uniquely resolved document-to-document links. Source and target are logical
    /// keys; endpoints and line citations refer to the document versions in this snapshot.
    pub fn document_links(
        &self,
        source_key: Option<&str>,
        target_key: Option<&str>,
        limit: usize,
    ) -> Result<Vec<CorpusRelation>> {
        let mut read = LinkReader::new(self);
        read.relations(source_key.map(key_id), target_key.map(key_id), limit)
    }

    pub(crate) fn links_by_uid(
        &self,
        source: Option<Uid>,
        target: Option<Uid>,
        limit: usize,
    ) -> Result<Vec<CorpusRelation>> {
        let mut read = LinkReader::new(self);
        let mut ids = [None, None];
        for (index, uid) in [source, target].into_iter().enumerate() {
            if let Some(uid) = uid {
                if self.node(uid)?.is_none() {
                    return Ok(vec![]);
                }
                let Some(record) = self.link_record(uid)? else {
                    return Ok(vec![]);
                };
                let id = key_id(&record.key);
                if self.active_document(&id)? != Some(uid) {
                    return Ok(vec![]);
                }
                read.records.insert(id, Some(Rc::new(record)));
                ids[index] = Some(id);
            }
        }
        read.relations(ids[0], ids[1], limit)
    }
}

struct LinkReader<'s, 'v> {
    view: &'s GraphSnapshot<'v>,
    records: BTreeMap<Id, Option<Rc<LinkRecord>>>,
    resolved: BTreeMap<DocumentTarget, Option<Rc<LinkRecord>>>,
}

impl<'s, 'v> LinkReader<'s, 'v> {
    fn new(view: &'s GraphSnapshot<'v>) -> Self {
        Self {
            view,
            records: BTreeMap::new(),
            resolved: BTreeMap::new(),
        }
    }

    fn visible(&mut self, id: Id) -> Result<Option<Rc<LinkRecord>>> {
        if let Some(record) = self.records.get(&id) {
            return Ok(record.clone());
        }
        let record = if let Some(uid) = self.view.active_document(&id)?
            && self.view.node(uid)?.is_some()
        {
            Some(Rc::new(self.view.link_record(uid)?.ok_or(
                Error::Corrupt("missing active document link metadata"),
            )?))
        } else {
            None
        };
        self.records.insert(id, record.clone());
        Ok(record)
    }

    fn candidates(&self, prefix: &[u8]) -> Result<BTreeSet<Id>> {
        let mut ids = BTreeSet::new();
        for entry in self.view.inner.prefix(&self.view.keys[CORPUS], prefix) {
            ids.insert(number(&entry.key()?[prefix.len()..])?);
        }
        Ok(ids)
    }

    fn resolve(&mut self, selector: &DocumentTarget) -> Result<Option<Rc<LinkRecord>>> {
        if let Some(hit) = self.resolved.get(selector) {
            return Ok(hit.clone());
        }
        let target = match selector {
            DocumentTarget::Key(key) => self.visible(key_id(key))?,
            DocumentTarget::Alias(name) => {
                let mut hit = None;
                for id in self.candidates(&alias_prefix(name))? {
                    if let Some(candidate) = self.visible(id)?
                        && candidate.links.aliases.binary_search(name).is_ok()
                    {
                        if hit.is_some() {
                            hit = None;
                            break;
                        }
                        hit = Some(candidate);
                    }
                }
                hit
            }
        };
        self.resolved.insert(selector.clone(), target.clone());
        Ok(target)
    }

    fn relations(
        &mut self,
        source: Option<Id>,
        target: Option<Id>,
        limit: usize,
    ) -> Result<Vec<CorpusRelation>> {
        if limit == 0 {
            return Ok(vec![]);
        }
        let target = match target {
            Some(id) => match self.visible(id)? {
                Some(r) => Some(r),
                None => return Ok(vec![]),
            },
            None => None,
        };
        let mut rows = Vec::new();
        if let Some(id) = source {
            if let Some(record) = self.visible(id)? {
                self.collect(&record, target.as_deref(), limit, &mut rows)?;
            }
        } else if let Some(target) = &target {
            let mut candidates =
                self.candidates(&selector_prefix(&DocumentTarget::Key(target.key.clone())))?;
            for name in &target.links.aliases {
                candidates.extend(
                    self.candidates(&selector_prefix(&DocumentTarget::Alias(name.clone())))?,
                );
            }
            // Reverse postings use logical keys. Sort on active UIDs below to
            // keep their public order stable across branches and replacements.
            for id in candidates {
                if let Some(source) = self.visible(id)? {
                    self.collect(&source, Some(target), usize::MAX, &mut rows)?;
                }
            }
        } else {
            // Complete each source in UID order, then stop as soon as the
            // requested page is full. Old and inaccessible sources do not count.
            for entry in self.view.inner.prefix(&self.view.keys[CORPUS], [SOURCE]) {
                let (key, value) = entry.into_inner()?;
                let uid = Uid::from_be_bytes(number(&key[1..])?);
                if let Some(source) = self.visible(number(&value)?)?
                    && source.uid == uid
                {
                    self.collect(&source, None, limit, &mut rows)?;
                    if rows.len() == limit {
                        break;
                    }
                }
            }
        }
        rows.sort_unstable_by_key(|r| (r.subject_uid, r.object_uid));
        rows.truncate(limit);
        Ok(rows)
    }

    fn collect(
        &mut self,
        source: &LinkRecord,
        target: Option<&LinkRecord>,
        limit: usize,
        rows: &mut Vec<CorpusRelation>,
    ) -> Result<()> {
        let mut by_target = BTreeMap::new();
        for reference in &source.links.references {
            if let Some(target) = target {
                let matches = match &reference.target {
                    DocumentTarget::Key(key) => *key == target.key,
                    DocumentTarget::Alias(name) => target.links.aliases.binary_search(name).is_ok(),
                };
                if !matches {
                    continue;
                }
            }
            let Some(dest) = self.resolve(&reference.target)? else {
                continue;
            };
            if dest.uid == source.uid || target.is_some_and(|t| t.uid != dest.uid) {
                continue;
            }
            let (_, lines) = by_target
                .entry(dest.uid)
                .or_insert_with(|| (dest, BTreeSet::new()));
            lines.insert(reference.line);
        }
        for (dest, lines) in by_target
            .into_values()
            .take(limit.saturating_sub(rows.len()))
        {
            let citation = |line| CorpusCitation {
                document: source.uid,
                key: source.key.clone(),
                branch: source.branch,
                revision: source.revision,
                location: SourceLocation::Lines {
                    first: line,
                    last: line,
                },
            };
            let entity = |key: &str| Entity {
                kind: "document".into(),
                name: key.into(),
            };
            rows.push(CorpusRelation {
                subject_uid: source.uid,
                subject: entity(&source.key),
                predicate: DOCUMENT_LINK_PREDICATE.into(),
                object_uid: dest.uid,
                object: entity(&dest.key),
                sources: lines.into_iter().map(citation).collect(),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PersistMode, Vault};
    use arco_proto::AccessRing;

    fn input(key: &str) -> CorpusInput {
        CorpusInput {
            key: key.into(),
            title: key.into(),
            original: b"physical line".into(),
            ring: AccessRing::Public,
            scope: 0,
            segments: vec![],
            claims: vec![],
        }
    }

    fn mentioning(name: &str) -> DocumentLinkInput {
        DocumentLinkInput {
            aliases: vec![],
            references: vec![DocumentReference {
                target: DocumentTarget::Key(name.into()),
                line: 1,
            }],
        }
    }

    #[test]
    fn legacy_uids_are_backfilled_once_without_inventing_declarations_or_revisions() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let vault = Vault::open(dir.path(), PersistMode::Buffer)?;
        let (target, _) = vault.import_document(0, input("legacy"))?;
        let mut batch = vault.db.batch();
        batch.remove(&vault.keys[CORPUS], record_key(target.uid));
        batch.remove(&vault.keys[crate::storage::META], INDEX_HEAD);
        batch.commit()?;
        drop(vault);

        let vault = Vault::open(dir.path(), PersistMode::Buffer)?;
        let old = vault.snapshot()?;
        assert_eq!(old.revision(), target.revision);
        assert!(
            old.link_record(target.uid)?
                .unwrap()
                .links
                .references
                .is_empty()
        );
        assert!(!vault.import_document(0, input("legacy"))?.1);
        let (source, _) =
            vault.import_document_with_links(0, input("new source"), &[], mentioning("legacy"))?;
        assert!(
            vault
                .snapshot()?
                .incoming(target.uid, DOCUMENT_LINK_PREDICATE)?
                .contains(source.uid)
        );
        assert!(old.document_links(None, None, 1)?.is_empty());
        Ok(())
    }

    #[test]
    fn publishing_a_target_and_querying_its_backlinks_skip_unrelated_sources() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let vault = Vault::open(dir.path(), PersistMode::Buffer)?;
        let (noise, _) = vault.import_document_with_links(
            0,
            input("unrelated"),
            &[],
            mentioning("elsewhere"),
        )?;
        let (source, _) =
            vault.import_document_with_links(0, input("source"), &[], mentioning("late"))?;
        // Poison an unrelated fixture record: any decoding of its declarations
        // during publication or the direct reverse lookup would fail this test.
        let mut batch = vault.db.batch();
        batch.insert(
            &vault.keys[CORPUS],
            record_key(noise.uid),
            b"invalid archive",
        );
        batch.commit()?;
        let (late, _) = vault.import_document(0, input("late"))?;
        let view = vault.snapshot()?;
        let rows = view.document_links(None, Some("late"), 1)?;
        assert_eq!(
            (rows[0].subject_uid, rows[0].object_uid),
            (source.uid, late.uid)
        );
        assert_eq!(
            view.corpus_edge_sources(source.uid, DOCUMENT_LINK_PREDICATE, late.uid)?
                .len(),
            1
        );
        Ok(())
    }
}
