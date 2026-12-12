//! Fields of a document and the index that finds entities by field value (P01 piece 3).
//!
//! A document may name the entity it describes (`subject`) and give it fields: text, integer,
//! boolean or null. The fields belong to the document version, so history, branches, merges and
//! purges treat them like the version's relations. Three corpus records carry them:
//!
//! - `FIELDS`, one per document version, keyed by the version's UID: key, subject, fields.
//! - `SUBJECT`, one per document version with a subject, keyed by the subject's kind: the
//!   entities of a kind that some document describes.
//! - `FIELD`, one per indexed field of a version, keyed by field and value: the entities with
//!   that value. Only the fields listed by `Vault::index_fields` are indexed.
//!
//! Like the relation postings of `projection`, the rows are immutable and carry the document
//! UID: a row counts only while its document is the active version of its key in the view
//! being read, and while the reader may see the document and the subject. An entity described
//! by several documents has a value when at least one of them gives it.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use arco_proto::{BranchId, Direction, RevSeq, Uid};
use fjall::{OwnedWriteBatch, Readable};
use roaring::RoaringTreemap;
use serde::{Deserialize, Serialize};

use crate::corpus::{Entity, normalized};
use crate::storage::{CORPUS, Keyspaces, META};
use crate::{Error, GraphSnapshot, Result, Vault, number};

/// Entities with a field value: field digest, value digest, subject, key digest, document.
pub(crate) const FIELD: u8 = 14;
/// Subject and fields of one document version, by document UID.
pub(crate) const FIELDS: u8 = 15;
/// Entities of a kind described by a document: kind digest, subject, key digest, document.
pub(crate) const SUBJECT: u8 = 16;
/// The fields whose index rows are complete, as a JSON list.
const INDEXED: &str = "field_indexes_v1";
/// Longest field name, in bytes.
pub const FIELD_NAME_BYTES: usize = 256;

/// A field value.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(untagged)]
pub enum FieldValue {
    Null,
    Boolean(bool),
    Integer(i64),
    Text(String),
}

/// The entity a document describes and its fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocumentFields {
    pub subject: Entity,
    #[serde(default)]
    pub fields: BTreeMap<String, FieldValue>,
}

/// What a document version stores: its key and revision, and the resolved subject.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct FieldRecord {
    pub(crate) key: String,
    pub(crate) revision: RevSeq,
    pub(crate) subject: Entity,
    pub(crate) subject_uid: Uid,
    pub(crate) fields: BTreeMap<String, FieldValue>,
}

impl FieldRecord {
    pub(crate) fn input(&self) -> DocumentFields {
        DocumentFields {
            subject: self.subject.clone(),
            fields: self.fields.clone(),
        }
    }
}

pub(crate) fn check(fields: &DocumentFields) -> Result<()> {
    if normalized(&fields.subject.kind).is_empty() || normalized(&fields.subject.name).is_empty() {
        return Err(Error::Invalid("a document subject needs a kind and a name"));
    }
    if fields
        .fields
        .keys()
        .any(|name| name.trim().is_empty() || name.len() > FIELD_NAME_BYTES)
    {
        return Err(Error::Invalid("a field name needs 1 to 256 bytes of text"));
    }
    Ok(())
}

/// Puts a sequence number in the fields: a text value that is exactly `{n}` becomes the
/// integer, and `{n}` inside a longer text becomes its digits.
pub(crate) fn number_fields(fields: &mut DocumentFields, number: u64) {
    let placeholder = crate::sequence::NUMBER_PLACEHOLDER;
    for value in fields.fields.values_mut() {
        if let FieldValue::Text(text) = value {
            if text == placeholder {
                *value = i64::try_from(number).map_or_else(
                    |_| FieldValue::Text(number.to_string()),
                    FieldValue::Integer,
                );
            } else if text.contains(placeholder) {
                *text = text.replace(placeholder, &number.to_string());
            }
        }
    }
}

fn digest(label: &str, text: &str) -> [u8; 32] {
    *blake3::hash(format!("{label}:{text}").as_bytes()).as_bytes()
}

fn field_digest(name: &str) -> [u8; 32] {
    digest("field", name)
}

fn value_digest(value: &FieldValue) -> Result<[u8; 32]> {
    Ok(*blake3::hash(&encode(value)?).as_bytes())
}

fn kind_digest(kind: &str) -> [u8; 32] {
    digest("kind", &normalized(kind))
}

fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    serde_json::to_vec(value).map_err(|_| Error::Corrupt("field value cannot be encoded"))
}

fn decode<T: for<'de> Deserialize<'de>>(bytes: &[u8]) -> Result<T> {
    serde_json::from_slice(bytes).map_err(|_| Error::Corrupt("invalid field record"))
}

fn record_key(document: Uid) -> Vec<u8> {
    [&[FIELDS][..], &document.to_be_bytes()].concat()
}

fn row(prefix: &[u8], subject: Uid, key_id: &[u8; 32], document: Uid) -> Vec<u8> {
    [
        prefix,
        &subject.to_be_bytes(),
        key_id,
        &document.to_be_bytes(),
    ]
    .concat()
}

fn field_prefix(name: &str) -> Vec<u8> {
    [&[FIELD][..], &field_digest(name)].concat()
}

fn value_prefix(name: &str, value: &FieldValue) -> Result<Vec<u8>> {
    Ok([field_prefix(name).as_slice(), &value_digest(value)?].concat())
}

fn kind_prefix(kind: &str) -> Vec<u8> {
    [&[SUBJECT][..], &kind_digest(kind)].concat()
}

/// The fields whose index is complete in this snapshot.
pub(crate) fn indexed(snapshot: &impl Readable, keys: &Keyspaces) -> Result<BTreeSet<String>> {
    snapshot
        .get(&keys[META], INDEXED)?
        .map(|bytes| decode(&bytes))
        .transpose()
        .map(Option::unwrap_or_default)
}

/// Writes the records of one new document version.
pub(crate) fn stage(
    batch: &mut OwnedWriteBatch,
    keys: &Keyspaces,
    indexed: &BTreeSet<String>,
    document: Uid,
    record: &FieldRecord,
) -> Result<()> {
    let key_id = *blake3::hash(record.key.as_bytes()).as_bytes();
    batch.insert(&keys[CORPUS], record_key(document), encode(record)?);
    batch.insert(
        &keys[CORPUS],
        row(
            &kind_prefix(&record.subject.kind),
            record.subject_uid,
            &key_id,
            document,
        ),
        [],
    );
    for (name, value) in &record.fields {
        if indexed.contains(name) {
            stage_value(
                batch,
                keys,
                name,
                value,
                record.subject_uid,
                &key_id,
                document,
            )?;
        }
    }
    Ok(())
}

fn stage_value(
    batch: &mut OwnedWriteBatch,
    keys: &Keyspaces,
    name: &str,
    value: &FieldValue,
    subject: Uid,
    key_id: &[u8; 32],
    document: Uid,
) -> Result<()> {
    batch.insert(
        &keys[CORPUS],
        row(&value_prefix(name, value)?, subject, key_id, document),
        encode(value)?,
    );
    Ok(())
}

/// The rows of `FIELD` and `SUBJECT` end with the key digest and the document UID.
fn tail(key: &[u8]) -> Result<([u8; 32], Uid)> {
    let n = key.len();
    if n < 40 {
        return Err(Error::Corrupt("invalid field row"));
    }
    Ok((
        number(&key[n - 40..n - 8])?,
        Uid::from_be_bytes(number(&key[n - 8..])?),
    ))
}

fn subject_of(key: &[u8], prefix_len: usize) -> Result<Uid> {
    Ok(Uid::from_be_bytes(number(
        key.get(prefix_len..prefix_len + 8)
            .ok_or(Error::Corrupt("invalid field row"))?,
    )?))
}

/// A condition of `corpus_select`. Each one is the set of entities that satisfy it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum Condition {
    All {
        all: Vec<Condition>,
    },
    Any {
        any: Vec<Condition>,
    },
    Not {
        not: Box<Condition>,
    },
    /// Entities with this field value in one of their active documents.
    Field {
        field: String,
        equals: FieldValue,
    },
    /// Entities with this relation to (`to`) or from (`from`) the named entity.
    Related {
        related: String,
        #[serde(default)]
        to: Option<Entity>,
        #[serde(default)]
        from: Option<Entity>,
    },
}

/// A `corpus_select` question.
#[derive(Debug, Clone)]
pub struct Select {
    /// Kind of the entities to return: those a visible active document describes.
    pub kind: String,
    pub condition: Option<Condition>,
    /// Fields to return; `None` returns all of them.
    pub fields: Option<Vec<String>>,
    /// Return only entities with a UID above this one.
    pub after: Option<Uid>,
    pub limit: usize,
}

/// A document that describes a selected entity.
#[derive(Debug, Clone, Serialize)]
pub struct SelectSource {
    pub key: String,
    pub document: Uid,
    pub version_revision: RevSeq,
    pub fields: BTreeMap<String, FieldValue>,
}

/// A selected entity.
#[derive(Debug, Clone, Serialize)]
pub struct SelectRow {
    pub uid: Uid,
    pub kind: String,
    pub name: String,
    pub sources: Vec<SelectSource>,
}

#[derive(Debug, Default)]
pub struct SelectPage {
    pub rows: Vec<SelectRow>,
    /// Pass as `after` to read the next page; `None` on the last one.
    pub next_after: Option<Uid>,
    /// Fields of the question read without their index (slower, but complete).
    pub unindexed: Vec<String>,
}

/// One value of a field with the number of entities that have it.
#[derive(Debug, Clone, Serialize)]
pub struct FieldCount {
    pub value: FieldValue,
    pub entities: u64,
}

/// The active document versions of recent views, by lineage (branch and revision of each
/// step). A revision never changes once it is the head, so a set read for a lineage stays
/// true until a purge rewrites the pointers (see purge.rs, which clears it).
#[derive(Default)]
pub(crate) struct ActiveCache(std::sync::Mutex<VecDeque<ActiveEntry>>);

struct ActiveEntry {
    lineage: Vec<(BranchId, RevSeq)>,
    active: Arc<RoaringTreemap>,
}

impl ActiveCache {
    /// Views kept: the head and a few revisions before it, for pages read while others write.
    const LIMIT: usize = 4;

    pub(crate) fn clear(&self) {
        if let Ok(mut entries) = self.0.lock() {
            entries.clear();
        }
    }

    fn get(&self, lineage: &[(BranchId, RevSeq)]) -> Option<Arc<RoaringTreemap>> {
        let entries = self.0.lock().ok()?;
        entries
            .iter()
            .find(|entry| entry.lineage == lineage)
            .map(|entry| Arc::clone(&entry.active))
    }

    fn insert(&self, lineage: &[(BranchId, RevSeq)], active: &Arc<RoaringTreemap>) {
        let Ok(mut entries) = self.0.lock() else {
            return;
        };
        if entries.iter().any(|entry| entry.lineage == lineage) {
            return;
        }
        if entries.len() == Self::LIMIT {
            entries.pop_front();
        }
        entries.push_back(ActiveEntry {
            lineage: lineage.to_vec(),
            active: Arc::clone(active),
        });
    }
}

struct Reader<'s, 'a> {
    view: &'s GraphSnapshot<'a>,
    visible: RoaringTreemap,
    indexed: BTreeSet<String>,
    /// Active document versions of the view, read once in key order on first use, or taken
    /// from the vault's cache when another question read them for the same lineage.
    active: Option<Arc<RoaringTreemap>>,
    unindexed: BTreeSet<String>,
}

impl<'s, 'a> Reader<'s, 'a> {
    fn new(view: &'s GraphSnapshot<'a>) -> Result<Self> {
        Ok(Self {
            visible: view.read_visibility()?.bitmap.clone(),
            indexed: indexed(&view.inner, view.keys)?,
            view,
            active: None,
            unindexed: BTreeSet::new(),
        })
    }

    /// A row counts while its document is the visible active version of its key.
    /// One sequential read of the active-version pointers is far cheaper than one point
    /// lookup per row: a pointer is a revisioned series, and a cold lookup reads every table.
    fn live(&mut self, subject: Uid, _key_id: [u8; 32], document: Uid) -> Result<bool> {
        if !self.visible.contains(document) || !self.visible.contains(subject) {
            return Ok(false);
        }
        if self.active.is_none() {
            self.active = Some(self.view.shared_active_documents()?);
        }
        Ok(self
            .active
            .as_ref()
            .is_some_and(|active| active.contains(document)))
    }

    /// Live (subject, document) pairs of the rows under a prefix.
    fn rows(&mut self, prefix: &[u8]) -> Result<Vec<(Uid, Uid, fjall::UserValue)>> {
        let mut rows = Vec::new();
        for entry in self.view.inner.prefix(&self.view.keys[CORPUS], prefix) {
            let (key, value) = entry.into_inner()?;
            let (key_id, document) = tail(&key)?;
            let subject = subject_of(&key, key.len() - 48)?;
            if self.live(subject, key_id, document)? {
                rows.push((subject, document, value));
            }
        }
        Ok(rows)
    }

    fn kind(&mut self, kind: &str) -> Result<RoaringTreemap> {
        Ok(self
            .rows(&kind_prefix(kind))?
            .into_iter()
            .map(|(subject, _, _)| subject)
            .collect())
    }

    fn record(&self, document: Uid) -> Result<Option<FieldRecord>> {
        self.view
            .inner
            .get(&self.view.keys[CORPUS], record_key(document))?
            .map(|bytes| decode(&bytes))
            .transpose()
    }

    fn field(&mut self, kind: &str, name: &str, value: &FieldValue) -> Result<RoaringTreemap> {
        if self.indexed.contains(name) {
            return Ok(self
                .rows(&value_prefix(name, value)?)?
                .into_iter()
                .map(|(subject, _, _)| subject)
                .collect());
        }
        // Without its index a field is read from the documents of the kind.
        self.unindexed.insert(name.into());
        let mut matching = RoaringTreemap::new();
        for (subject, document, _) in self.rows(&kind_prefix(kind))? {
            if matching.contains(subject) {
                continue;
            }
            if self
                .record(document)?
                .is_some_and(|record| record.fields.get(name) == Some(value))
            {
                matching.insert(subject);
            }
        }
        Ok(matching)
    }

    fn related(
        &mut self,
        predicate: &str,
        entity: &Entity,
        direction: Direction,
    ) -> Result<RoaringTreemap> {
        let predicate = crate::text::canonical_label(predicate);
        let mut result = RoaringTreemap::new();
        for uid in self.view.corpus_entity_uids(entity)? {
            if !self.visible.contains(uid) {
                continue;
            }
            if predicate == crate::DOCUMENT_LINK_PREDICATE {
                result |=
                    self.view
                        .projected_neighbors(uid, &predicate, direction, &self.visible)?;
                continue;
            }
            // Relation postings: tag, bound UID, predicate digest, other UID, key digest,
            // document UID (see projection.rs). IN is bound to the object, OUT to the subject.
            let tag = match direction {
                Direction::Reverse => crate::projection::IN,
                _ => crate::projection::OUT,
            };
            let prefix = [
                &[tag][..],
                &uid.to_be_bytes(),
                blake3::hash(predicate.as_bytes()).as_bytes(),
            ]
            .concat();
            for entry in self.view.inner.prefix(&self.view.keys[CORPUS], prefix) {
                let key = entry.key()?;
                if key.len() != 89 {
                    return Err(Error::Corrupt("invalid relation posting"));
                }
                let other = Uid::from_be_bytes(number(&key[41..49])?);
                let document = Uid::from_be_bytes(number(&key[81..89])?);
                if !result.contains(other) && self.live(other, number(&key[49..81])?, document)? {
                    result.insert(other);
                }
            }
        }
        Ok(result)
    }

    fn eval(
        &mut self,
        kind: &str,
        condition: &Condition,
        universe: &mut Option<RoaringTreemap>,
    ) -> Result<RoaringTreemap> {
        Ok(match condition {
            Condition::All { all } => {
                let mut result: Option<RoaringTreemap> = None;
                for item in all {
                    let set = self.eval(kind, item, universe)?;
                    result = Some(match result {
                        Some(result) => result & set,
                        None => set,
                    });
                    if result.as_ref().is_some_and(RoaringTreemap::is_empty) {
                        break;
                    }
                }
                match result {
                    Some(result) => result,
                    None => self.universe(kind, universe)?,
                }
            }
            Condition::Any { any } => {
                let mut result = RoaringTreemap::new();
                for item in any {
                    result |= self.eval(kind, item, universe)?;
                }
                result
            }
            Condition::Not { not } => {
                let set = self.eval(kind, not, universe)?;
                self.universe(kind, universe)? - set
            }
            Condition::Field { field, equals } => self.field(kind, field, equals)?,
            Condition::Related { related, to, from } => match (to, from) {
                (Some(entity), None) => self.related(related, entity, Direction::Reverse)?,
                (None, Some(entity)) => self.related(related, entity, Direction::Forward)?,
                _ => {
                    return Err(Error::Invalid(
                        "a related condition needs exactly one of to and from",
                    ));
                }
            },
        })
    }

    fn universe(
        &mut self,
        kind: &str,
        universe: &mut Option<RoaringTreemap>,
    ) -> Result<RoaringTreemap> {
        if let Some(set) = universe {
            return Ok(set.clone());
        }
        let set = self.kind(kind)?;
        *universe = Some(set.clone());
        Ok(set)
    }

    /// The visible active documents that describe an entity of this kind, in key order.
    fn sources(
        &mut self,
        kind: &str,
        subject: Uid,
        fields: Option<&[String]>,
    ) -> Result<Vec<SelectSource>> {
        let prefix = [kind_prefix(kind).as_slice(), &subject.to_be_bytes()].concat();
        let mut sources = Vec::new();
        for (_, document, _) in self.rows(&prefix)? {
            let record = self
                .record(document)?
                .ok_or(Error::Corrupt("missing field record"))?;
            let mut values = record.fields;
            if let Some(names) = fields {
                values.retain(|name, _| names.contains(name));
            }
            sources.push(SelectSource {
                key: record.key,
                document,
                version_revision: record.revision,
                fields: values,
            });
        }
        sources.sort_by(|a, b| a.key.cmp(&b.key));
        Ok(sources)
    }
}

fn check_condition(condition: &Condition, depth: usize) -> Result<()> {
    if depth > 32 {
        return Err(Error::Invalid("conditions nest at most 32 levels"));
    }
    match condition {
        Condition::All { all: items } | Condition::Any { any: items } => {
            for item in items {
                check_condition(item, depth + 1)?;
            }
        }
        Condition::Not { not } => check_condition(not, depth + 1)?,
        Condition::Field { field, .. } => {
            if field.trim().is_empty() {
                return Err(Error::Invalid("a field condition needs a field name"));
            }
        }
        Condition::Related { related, to, from } => {
            if related.trim().is_empty() || to.is_some() == from.is_some() {
                return Err(Error::Invalid(
                    "a related condition needs a predicate and exactly one of to and from",
                ));
            }
        }
    }
    Ok(())
}

impl GraphSnapshot<'_> {
    /// The active document versions of this view, from the vault's cache when it has them.
    fn shared_active_documents(&self) -> Result<Arc<RoaringTreemap>> {
        if let Some(active) = self.active_cache.and_then(|cache| cache.get(&self.lineage)) {
            return Ok(active);
        }
        let active = Arc::new(self.active_documents()?);
        if let Some(cache) = self.active_cache {
            cache.insert(&self.lineage, &active);
        }
        Ok(active)
    }

    /// The UIDs of the active document versions of this view, in one pass per branch.
    pub(crate) fn active_documents(&self) -> Result<RoaringTreemap> {
        let mut latest = std::collections::HashMap::<[u8; 32], Uid>::new();
        for &(branch, at) in &self.lineage {
            let prefix = [
                &[crate::projection::ACTIVE_DOCUMENT][..],
                &branch.to_be_bytes(),
            ]
            .concat();
            // Ordered by key, then revision: the last one at or before `at` wins, and a later
            // branch of the lineage overrides its ancestors.
            for entry in self.inner.prefix(&self.keys[CORPUS], prefix) {
                let (key, value) = entry.into_inner()?;
                if key.len() != 49 {
                    return Err(Error::Corrupt("invalid active document key"));
                }
                if RevSeq::from_be_bytes(number(&key[41..])?) > at {
                    continue;
                }
                latest.insert(number(&key[9..41])?, Uid::from_be_bytes(number(&value)?));
            }
        }
        Ok(latest.into_values().collect())
    }

    /// Subject and fields of a visible document version, when it has them.
    pub fn document_fields(&self, document: Uid) -> Result<Option<DocumentFields>> {
        Ok(self.document_subject(document)?.map(|(_, fields)| fields))
    }

    /// The subject's UID with the subject and fields of a visible document version.
    pub fn document_subject(&self, document: Uid) -> Result<Option<(Uid, DocumentFields)>> {
        if self.node(document)?.is_none() {
            return Ok(None);
        }
        Ok(self
            .document_record(document)?
            .map(|record| (record.subject_uid, record.input())))
    }

    pub(crate) fn document_record(&self, document: Uid) -> Result<Option<FieldRecord>> {
        self.inner
            .get(&self.keys[CORPUS], record_key(document))?
            .map(|bytes| decode(&bytes))
            .transpose()
    }

    /// G11: the whole set of entities that `corpus_select` would answer for a kind and a
    /// condition, every page together, without reading names or fields.
    pub(crate) fn selection(
        &self,
        kind: &str,
        condition: Option<&Condition>,
    ) -> Result<RoaringTreemap> {
        if normalized(kind).is_empty() {
            return Err(Error::Invalid("a select guard needs a kind"));
        }
        if let Some(condition) = condition {
            check_condition(condition, 0)?;
        }
        let mut reader = Reader::new(self)?;
        let mut universe = None;
        let matching = match condition {
            Some(condition) => reader.eval(kind, condition, &mut universe)?,
            None => reader.universe(kind, &mut universe)?,
        };
        let mut selected = RoaringTreemap::new();
        for uid in matching.iter() {
            // The same filter as corpus_select: an entity of the kind with a visible source.
            if !reader.sources(kind, uid, Some(&[]))?.is_empty() {
                selected.insert(uid);
            }
        }
        Ok(selected)
    }

    /// Entities of a kind that satisfy a condition, in UID order, a page at a time.
    pub fn corpus_select(&self, select: &Select) -> Result<SelectPage> {
        if normalized(&select.kind).is_empty() {
            return Err(Error::Invalid("corpus_select needs a kind"));
        }
        if select.limit == 0 {
            return Err(Error::Invalid("select limit must be at least 1"));
        }
        if let Some(condition) = &select.condition {
            check_condition(condition, 0)?;
        }
        let mut reader = Reader::new(self)?;
        let mut universe = None;
        let matching = match &select.condition {
            Some(condition) => reader.eval(&select.kind, condition, &mut universe)?,
            None => reader.universe(&select.kind, &mut universe)?,
        };
        let mut page = SelectPage::default();
        let start = select.after.map_or(0, |after| after.saturating_add(1));
        for uid in matching.iter().skip_while(|uid| *uid < start) {
            // Rows of other kinds can match a field or a relation: keep the requested kind.
            let sources = reader.sources(&select.kind, uid, select.fields.as_deref())?;
            if sources.is_empty() {
                continue;
            }
            if page.rows.len() == select.limit {
                page.next_after = page.rows.last().map(|row| row.uid);
                break;
            }
            let node = self
                .node(uid)?
                .ok_or(Error::Corrupt("missing selected entity"))?;
            let name = String::from_utf8(self.original(uid)?.unwrap_or_default())
                .map_err(|_| Error::Corrupt("entity name is not UTF-8"))?;
            page.rows.push(SelectRow {
                uid,
                kind: node.kind,
                name,
                sources,
            });
        }
        page.unindexed = reader.unindexed.into_iter().collect();
        Ok(page)
    }

    /// The values of a field with the number of visible entities that have each one, most
    /// frequent first. Without `kind` the field must be indexed.
    pub fn corpus_field_values(
        &self,
        field: &str,
        kind: Option<&str>,
        limit: usize,
    ) -> Result<(Vec<FieldCount>, bool)> {
        if field.trim().is_empty() {
            return Err(Error::Invalid("field values need a field name"));
        }
        let mut reader = Reader::new(self)?;
        let within = kind.map(|kind| reader.kind(kind)).transpose()?;
        let mut values = BTreeMap::<FieldValue, RoaringTreemap>::new();
        let indexed = reader.indexed.contains(field);
        if indexed {
            for (subject, _, value) in reader.rows(&field_prefix(field))? {
                if within.as_ref().is_none_or(|set| set.contains(subject)) {
                    values.entry(decode(&value)?).or_default().insert(subject);
                }
            }
        } else {
            let kind = kind.ok_or(Error::Invalid(
                "this field is not indexed: give the kind of the entities",
            ))?;
            for (subject, document, _) in reader.rows(&kind_prefix(kind))? {
                if let Some(value) = reader
                    .record(document)?
                    .and_then(|mut record| record.fields.remove(field))
                {
                    values.entry(value).or_default().insert(subject);
                }
            }
        }
        let mut counts: Vec<FieldCount> = values
            .into_iter()
            .map(|(value, entities)| FieldCount {
                value,
                entities: entities.len(),
            })
            .collect();
        counts.sort_by(|a, b| b.entities.cmp(&a.entities).then(a.value.cmp(&b.value)));
        counts.truncate(limit);
        Ok((counts, indexed))
    }
}

impl Vault {
    /// Declares the indexed fields of this vault and builds the index of each field that was
    /// not complete, from the records already stored. Returns the rows written. Fields left out
    /// lose their declaration: declaring them again rebuilds what they missed.
    pub fn index_fields(&self, names: &[String]) -> Result<u64> {
        let wanted: BTreeSet<String> = names.iter().cloned().collect();
        if wanted
            .iter()
            .any(|name| name.trim().is_empty() || name.len() > FIELD_NAME_BYTES)
        {
            return Err(Error::Invalid("a field name needs 1 to 256 bytes of text"));
        }
        let _turn = self.writer.lock()?;
        let snapshot = self.db.snapshot();
        let built = indexed(&snapshot, &self.keys)?;
        if built == wanted {
            return Ok(0);
        }
        let missing: BTreeSet<&String> = wanted.difference(&built).collect();
        let mut batch = self.db.batch().durability(Some(self.durability));
        let mut rows = 0;
        if !missing.is_empty() {
            for entry in snapshot.prefix(&self.keys[CORPUS], [FIELDS]) {
                let (key, bytes) = entry.into_inner()?;
                let document = Uid::from_be_bytes(number(&key[1..])?);
                let record: FieldRecord = decode(&bytes)?;
                let key_id = *blake3::hash(record.key.as_bytes()).as_bytes();
                for (name, value) in &record.fields {
                    if missing.contains(name) {
                        stage_value(
                            &mut batch,
                            &self.keys,
                            name,
                            value,
                            record.subject_uid,
                            &key_id,
                            document,
                        )?;
                        rows += 1;
                    }
                }
            }
        }
        batch.insert(&self.keys[META], INDEXED, encode(&wanted)?);
        batch.commit()?;
        Ok(rows)
    }
}

/// Rows of the field records that name one of these documents, for a purge.
pub(crate) fn purge_rows(
    snapshot: &fjall::Snapshot,
    keys: &Keyspaces,
    documents: &BTreeSet<Uid>,
) -> Result<Vec<Vec<u8>>> {
    let mut rows = Vec::new();
    for document in documents {
        let key = record_key(*document);
        if snapshot.contains_key(&keys[CORPUS], &key)? {
            rows.push(key);
        }
    }
    for tag in [FIELD, SUBJECT] {
        for entry in snapshot.prefix(&keys[CORPUS], [tag]) {
            let key = entry.key()?;
            if documents.contains(&tail(&key)?.1) {
                rows.push(key.to_vec());
            }
        }
    }
    Ok(rows)
}

/// The subject of a document version, if it has one.
pub(crate) fn subject(
    snapshot: &fjall::Snapshot,
    keys: &Keyspaces,
    document: Uid,
) -> Result<Option<Uid>> {
    Ok(snapshot
        .get(&keys[CORPUS], record_key(document))?
        .map(|bytes| decode::<FieldRecord>(&bytes))
        .transpose()?
        .map(|record| record.subject_uid))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CorpusInput, DocumentFields, DocumentWrite};
    use arco_proto::AccessRing;

    impl ActiveCache {
        fn len(&self) -> usize {
            self.0.lock().map_or(0, |entries| entries.len())
        }
    }

    fn task(name: &str) -> DocumentWrite {
        DocumentWrite {
            fields: Some(DocumentFields {
                subject: Entity {
                    kind: "task".into(),
                    name: name.into(),
                },
                fields: BTreeMap::from([("stato".into(), FieldValue::Text("aperto".into()))]),
            }),
            ..DocumentWrite::new(CorpusInput {
                key: format!("plan/task/{name}"),
                title: name.into(),
                original: name.as_bytes().into(),
                ring: AccessRing::Public,
                scope: 0,
                segments: vec![],
                claims: vec![],
            })
        }
    }

    /// G8 note of vault-dev-01: a purge rewrites the active-version pointers without a new
    /// revision, so the cache must be emptied. Rows of a purged document are gone and its UID
    /// is no longer visible, so no answer of `corpus_select` shows a stale set: the cache is
    /// looked at directly.
    #[test]
    fn a_purge_empties_the_cache_of_active_versions() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let vault = Vault::open(dir.path(), crate::PersistMode::Buffer)?;
        vault.index_fields(&["stato".into()])?;
        vault.transact(0, vec![task("E-1"), task("E-2")])?;
        let question = Select {
            kind: "task".into(),
            condition: Some(Condition::Field {
                field: "stato".into(),
                equals: FieldValue::Text("aperto".into()),
            }),
            fields: None,
            after: None,
            limit: 10,
        };
        assert_eq!(vault.snapshot()?.corpus_select(&question)?.rows.len(), 2);
        assert_eq!(vault.active_cache.len(), 1);
        vault.purge_document("plan/task/E-1")?;
        assert_eq!(vault.active_cache.len(), 0);
        let rows = vault.snapshot()?.corpus_select(&question)?.rows;
        assert_eq!(
            rows.iter().map(|row| row.name.as_str()).collect::<Vec<_>>(),
            ["E-2"]
        );
        assert_eq!(vault.active_cache.len(), 1);
        Ok(())
    }
}
