//! Named sequences for numbered documents (for example the rows of a log).
//!
//! A sequence is a counter plus one entry per number. Both live in the corpus keyspace with the
//! same layout as document versions (`[tag][branch][id]` and a revision suffix), so branch
//! inheritance, retention and merges treat them like any other corpus series. The entry id keeps
//! the number in its last eight bytes, so the entries of one sequence are ordered by number.
//! Numbers start at 1 and advance only when a transaction commits: a refused transaction leaves
//! no gap.

use arco_proto::{BranchId, BranchState, RevSeq};
use fjall::Readable;

use crate::history::branch_record;
use crate::storage::{CORPUS, revised};
use crate::{CorpusDocument, Error, GraphSnapshot, Result, Vault};

/// Counter of a sequence: the last number given, big endian.
pub(crate) const SEQUENCE: u8 = 12;
/// One number of a sequence: the key of the document that took it.
pub(crate) const SEQUENCE_ENTRY: u8 = 13;
/// Longest sequence name, in bytes.
pub const SEQUENCE_NAME_BYTES: usize = 256;
/// The placeholder a numbered document's key must contain.
pub const NUMBER_PLACEHOLDER: &str = "{n}";

pub(crate) fn check_name(name: &str) -> Result<()> {
    if name.trim().is_empty() || name.len() > SEQUENCE_NAME_BYTES {
        return Err(Error::Invalid(
            "a sequence name needs 1 to 256 bytes of text",
        ));
    }
    Ok(())
}

fn name_hash(name: &str) -> [u8; 32] {
    *blake3::hash(format!("sequence:{name}").as_bytes()).as_bytes()
}

pub(crate) fn counter_id(name: &str) -> [u8; 32] {
    name_hash(name)
}

pub(crate) fn entry_id(name: &str, number: u64) -> [u8; 32] {
    let mut id = name_hash(name);
    id[24..].copy_from_slice(&number.to_be_bytes());
    id
}

pub(crate) fn named(tag: u8, branch: BranchId, id: &[u8; 32]) -> Vec<u8> {
    [&[tag][..], &branch.to_be_bytes(), id].concat()
}

/// What a view sees of the document that took a number.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Row {
    Visible,
    /// The document is there, outside the view's read context.
    Hidden,
    /// The document was removed.
    Removed,
}

/// A page of a sequence, in number order.
#[derive(Debug, Default)]
pub struct SequencePage {
    /// Visible documents with their number.
    pub documents: Vec<(u64, CorpusDocument)>,
    /// Pass as `after` to read the next page; `None` when there is no further visible entry.
    pub next_after: Option<u64>,
}

/// One entry of a sequence: the number and the key of the document that took it.
type Entry = (u64, Vec<u8>);

/// The entries of a sequence on one branch of the lineage, up to the revision the view takes.
struct BranchEntries {
    iter: fjall::Iter,
    at: RevSeq,
    /// The first entry read beyond the number just returned.
    ahead: Option<Entry>,
}

impl BranchEntries {
    /// The next number with its latest value: the revisions of one number are contiguous.
    fn next(&mut self) -> Result<Option<Entry>> {
        let mut current = self.ahead.take();
        for entry in self.iter.by_ref() {
            let (key, value) = entry.into_inner()?;
            if RevSeq::from_be_bytes(crate::number(&key[41..])?) > self.at {
                continue;
            }
            let number = u64::from_be_bytes(crate::number(&key[33..41])?);
            let read = (number, value.to_vec());
            match &current {
                Some((previous, _)) if *previous != number => {
                    self.ahead = Some(read);
                    break;
                }
                _ => current = Some(read),
            }
        }
        Ok(current)
    }
}

/// The branches of a lineage merged in number order; a later branch wins on the same number.
struct SequenceWalk {
    branches: Vec<(BranchEntries, Option<Entry>)>,
}

impl SequenceWalk {
    fn step(&mut self) -> Result<Option<Entry>> {
        let heads = self.branches.iter().filter_map(|(_, head)| head.as_ref());
        let Some(number) = heads.map(|(number, _)| *number).min() else {
            return Ok(None);
        };
        let mut found = None;
        for (cursor, head) in &mut self.branches {
            if head.as_ref().is_some_and(|(n, _)| *n == number) {
                found = head.take();
                *head = cursor.next()?;
            }
        }
        Ok(found)
    }
}

impl Iterator for SequenceWalk {
    type Item = Result<Entry>;

    fn next(&mut self) -> Option<Self::Item> {
        self.step().transpose()
    }
}

impl GraphSnapshot<'_> {
    /// The last number given by a sequence in this view, 0 when it has given none.
    pub(crate) fn sequence_last(&self, name: &str) -> Result<u64> {
        match self.corpus_version(SEQUENCE, &counter_id(name))? {
            Some(bytes) => Ok(u64::from_be_bytes(crate::number(
                bytes
                    .get(..8)
                    .ok_or(Error::Corrupt("invalid sequence counter"))?,
            )?)),
            None => Ok(0),
        }
    }

    /// Entries of the sequence above `after` in this view, in number order, as (number, key).
    fn sequence_entries(
        &self,
        name: &str,
        after: u64,
    ) -> Result<std::collections::BTreeMap<u64, Vec<u8>>> {
        self.sequence_walk(name, after)?.collect()
    }

    /// The same entries read one at a time, so that a page stops reading when it is full.
    fn sequence_walk(&self, name: &str, after: u64) -> Result<SequenceWalk> {
        let mut branches = Vec::new();
        if let Some(start) = after.checked_add(1) {
            for &(branch, at) in &self.lineage {
                let low = revised(&named(SEQUENCE_ENTRY, branch, &entry_id(name, start)), 0);
                let high = revised(
                    &named(SEQUENCE_ENTRY, branch, &entry_id(name, u64::MAX)),
                    RevSeq::MAX,
                );
                let mut cursor = BranchEntries {
                    iter: self.inner.range(&self.keys[CORPUS], low..=high),
                    at,
                    ahead: None,
                };
                let head = cursor.next()?;
                branches.push((cursor, head));
            }
        }
        Ok(SequenceWalk { branches })
    }

    /// Visible documents of a sequence with a number above `after`, at most `limit`.
    /// A number whose document was removed, or is outside this context, is skipped.
    pub fn corpus_sequence(&self, name: &str, after: u64, limit: usize) -> Result<SequencePage> {
        check_name(name)?;
        if limit == 0 {
            return Err(Error::Invalid("sequence limit must be at least 1"));
        }
        let mut page = SequencePage::default();
        for entry in self.sequence_walk(name, after)? {
            let (number, key) = entry?;
            let key = std::str::from_utf8(&key)
                .map_err(|_| Error::Corrupt("sequence entry key is not UTF-8"))?;
            let Some(document) = self.corpus_document(key)? else {
                continue;
            };
            if page.documents.len() == limit {
                page.next_after = page.documents.last().map(|(n, _)| *n);
                break;
            }
            page.documents.push((number, document));
        }
        Ok(page)
    }

    /// Every number of a sequence in this view with the key that took it, for export, and the
    /// last number given.
    ///
    /// In a view with a read context (`snapshot_for`) the rows are only those of documents the
    /// context sees (R-015): the row of a document outside it is hidden. A row whose document
    /// was removed is not hidden, but has no document to give either. When a hidden row has
    /// the highest number, the last number would tell it exists: the view then gives the
    /// highest number that is not hidden (coord-01, Q4). A context that sees every document gives
    /// every row and the true last number. Every public view has a context, also
    /// `Vault::snapshot` (public ring, global scope); only the writer's own view has none.
    pub fn sequence_numbers(&self, name: &str) -> Result<(u64, Vec<(u64, String)>)> {
        check_name(name)?;
        let last = self.sequence_last(name)?;
        let rows = self.sequence_rows(name)?;
        if self.context.is_none() {
            let entries = rows.into_iter().map(|(number, key, _)| (number, key));
            return Ok((last, entries.collect()));
        }
        let open = rows
            .iter()
            .filter(|(_, _, row)| *row != Row::Hidden)
            .map(|(number, _, _)| *number)
            .max()
            .unwrap_or(0);
        let hidden_above = rows
            .iter()
            .any(|(number, _, row)| *row == Row::Hidden && *number > open);
        let entries = rows
            .into_iter()
            .filter(|(_, _, row)| *row == Row::Visible)
            .map(|(number, key, _)| (number, key))
            .collect();
        Ok((if hidden_above { open } else { last }, entries))
    }

    /// Every row of a sequence with its key and what this view sees of its document.
    fn sequence_rows(&self, name: &str) -> Result<Vec<(u64, String, Row)>> {
        let mut rows = Vec::new();
        for (number, key) in self.sequence_entries(name, 0)? {
            let key = String::from_utf8(key)
                .map_err(|_| Error::Corrupt("sequence entry key is not UTF-8"))?;
            let row = match self.corpus_version(
                crate::corpus::DOCUMENT,
                blake3::hash(key.as_bytes()).as_bytes(),
            )? {
                None => Row::Removed,
                Some(bytes) => {
                    let document = rkyv::from_bytes::<CorpusDocument, crate::ArchiveError>(
                        &crate::aligned(&bytes),
                    )?;
                    if self.node(document.uid)?.is_some() {
                        Row::Visible
                    } else if self.stored_node(document.uid)?.is_some() {
                        Row::Hidden
                    } else {
                        Row::Removed
                    }
                }
            };
            rows.push((number, key, row));
        }
        Ok(rows)
    }

    /// Names of the sequences visible in this view.
    ///
    /// In a view with a read context a sequence is left out when its rows are all hidden or
    /// removed and at least one is hidden (R-015): a reader who sees none of its documents
    /// does not learn it exists. A sequence whose documents were all removed stays, so its
    /// numbers are not given again after an export.
    pub fn sequence_names(&self) -> Result<Vec<String>> {
        let names = self.stored_sequence_names()?;
        if self.context.is_none() {
            return Ok(names);
        }
        let mut shown = Vec::with_capacity(names.len());
        for name in names {
            let rows = self.sequence_rows(&name)?;
            let visible = rows.iter().any(|(_, _, row)| *row == Row::Visible);
            let hidden = rows.iter().any(|(_, _, row)| *row == Row::Hidden);
            if visible || !hidden {
                shown.push(name);
            }
        }
        Ok(shown)
    }

    fn stored_sequence_names(&self) -> Result<Vec<String>> {
        let mut names = std::collections::BTreeSet::new();
        for &(branch, at) in &self.lineage {
            let prefix = [&[SEQUENCE][..], &branch.to_be_bytes()].concat();
            for entry in self.inner.prefix(&self.keys[CORPUS], prefix) {
                let (key, value) = entry.into_inner()?;
                let revision = RevSeq::from_be_bytes(crate::number(&key[41..])?);
                if revision <= at && value.len() > 8 {
                    names.insert(
                        String::from_utf8(value[8..].to_vec())
                            .map_err(|_| Error::Corrupt("sequence name is not UTF-8"))?,
                    );
                }
            }
        }
        Ok(names.into_iter().collect())
    }
}

/// Counter value: the last number, then the name so exports can list sequences.
pub(crate) fn counter_value(last: u64, name: &str) -> Vec<u8> {
    [&last.to_be_bytes()[..], name.as_bytes()].concat()
}

struct SequenceExtension {
    last: u64,
    entries: Vec<(u64, String)>,
}

fn prepare_extension(
    base: &GraphSnapshot<'_>,
    name: &str,
    last: u64,
    entries: &[(u64, String)],
    require_documents: bool,
) -> Result<Option<SequenceExtension>> {
    check_name(name)?;
    if entries
        .iter()
        .any(|(number, _)| *number == 0 || *number > last)
    {
        return Err(Error::Invalid("a sequence number is outside its counter"));
    }
    let numbers: std::collections::BTreeSet<_> = entries.iter().map(|(n, _)| *n).collect();
    let keys: std::collections::BTreeSet<_> = entries.iter().map(|(_, key)| key.as_str()).collect();
    if numbers.len() != entries.len() || keys.len() != entries.len() {
        return Err(Error::Invalid("duplicate sequence slot or document"));
    }
    let before = base.sequence_last(name)?;
    let previous = base.sequence_entries(name, 0)?;
    let mut added = Vec::new();
    for (number, key) in entries {
        if let Some(old) = previous.get(number) {
            if old.as_slice() != key.as_bytes() {
                return Err(Error::MergeConflict(
                    "a sequence slot names another document",
                ));
            }
        } else {
            if *number <= before {
                return Err(Error::MergeConflict(
                    "a sequence number was already allocated",
                ));
            }
            if previous
                .values()
                .any(|old| old.as_slice() == key.as_bytes())
            {
                return Err(Error::MergeConflict(
                    "a document already has a sequence number",
                ));
            }
            added.push((*number, key.clone()));
        }
        if require_documents && base.corpus_document(key)?.is_none() {
            return Err(Error::Invalid("a sequence entry names a missing document"));
        }
    }
    let next = before.max(last);
    if next == before
        && added.is_empty()
        && base.corpus_version(SEQUENCE, &counter_id(name))?.is_some()
    {
        return Ok(None);
    }
    Ok(Some(SequenceExtension {
        last: next,
        entries: added,
    }))
}

impl Vault {
    /// Extend imported sequence metadata without replacing its existing slots or lowering its
    /// counter. Existing rows may be repeated identically. New rows must be above the previous
    /// counter: a hole may be a purged row, not an unused number. A retry consumes no revision.
    /// Like restore_sequence, this is a vault-owner SDK operation; it allocates no document.
    /// A waiting branch carries the changes through the ordinary merge conflict checks.
    pub fn extend_sequence(
        &self,
        branch: BranchId,
        name: &str,
        last: u64,
        entries: &[(u64, String)],
    ) -> Result<RevSeq> {
        let _turn = self.writer.lock()?;
        let base = GraphSnapshot::open(self.db.snapshot(), &self.keys, branch, None)?;
        let mut record = branch_record(&base.inner, &self.keys, branch)?;
        if record.state != BranchState::Active {
            return Err(Error::Invalid("branch is closed"));
        }
        let Some(planned) = prepare_extension(&base, name, last, entries, true)? else {
            return Ok(record.head_rev);
        };
        record.head_rev = crate::next_revision(&base.inner, &self.keys)?;
        let mut batch = self.db.batch().durability(Some(self.durability));
        batch.insert(
            &self.keys[CORPUS],
            revised(&named(SEQUENCE, branch, &counter_id(name)), record.head_rev),
            counter_value(planned.last, name),
        );
        for (number, key) in planned.entries {
            batch.insert(
                &self.keys[CORPUS],
                revised(
                    &named(SEQUENCE_ENTRY, branch, &entry_id(name, number)),
                    record.head_rev,
                ),
                key.as_bytes().to_vec(),
            );
        }
        self.publish(&mut batch, &record)?;
        batch.commit()?;
        Ok(record.head_rev)
    }

    /// Read-only slot/counter preflight for an import; does not reserve anything. Pending
    /// documents need not exist yet: the caller validates them and extend_sequence checks
    /// their presence when staging. Like restore, this is a vault-owner SDK operation.
    pub fn sequence_extension_needed(
        &self,
        branch: BranchId,
        name: &str,
        last: u64,
        entries: &[(u64, String)],
    ) -> Result<bool> {
        let base = GraphSnapshot::open(self.db.snapshot(), &self.keys, branch, None)?;
        if branch_record(&base.inner, &self.keys, branch)?.state != BranchState::Active {
            return Err(Error::Invalid("branch is closed"));
        }
        Ok(prepare_extension(&base, name, last, entries, false)?.is_some())
    }

    /// Recreates a sequence in a branch from an export: its last number and the keys that took
    /// each number. Every key must be a document of the branch. Used by restore.
    pub fn restore_sequence(
        &self,
        branch: BranchId,
        name: &str,
        last: u64,
        entries: &[(u64, String)],
    ) -> Result<RevSeq> {
        check_name(name)?;
        if entries
            .iter()
            .any(|(number, _)| *number == 0 || *number > last)
        {
            return Err(Error::Invalid("a sequence number is outside its counter"));
        }
        let _turn = self.writer.lock()?;
        let base = GraphSnapshot::open(self.db.snapshot(), &self.keys, branch, None)?;
        let mut record = branch_record(&base.inner, &self.keys, branch)?;
        if record.state != BranchState::Active {
            return Err(Error::Invalid("branch is closed"));
        }
        if base.sequence_last(name)? != 0 {
            return Err(Error::Invalid("the sequence already exists in this branch"));
        }
        for (_, key) in entries {
            if base.corpus_document(key)?.is_none() {
                return Err(Error::Invalid("a sequence entry names a missing document"));
            }
        }
        record.head_rev = crate::next_revision(&base.inner, &self.keys)?;
        let mut batch = self.db.batch().durability(Some(self.durability));
        batch.insert(
            &self.keys[CORPUS],
            revised(&named(SEQUENCE, branch, &counter_id(name)), record.head_rev),
            counter_value(last, name),
        );
        for (number, key) in entries {
            batch.insert(
                &self.keys[CORPUS],
                revised(
                    &named(SEQUENCE_ENTRY, branch, &entry_id(name, *number)),
                    record.head_rev,
                ),
                key.as_bytes().to_vec(),
            );
        }
        self.publish(&mut batch, &record)?;
        batch.commit()?;
        Ok(record.head_rev)
    }
}
