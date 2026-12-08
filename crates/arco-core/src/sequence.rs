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

/// A page of a sequence, in number order.
#[derive(Debug, Default)]
pub struct SequencePage {
    /// Visible documents with their number.
    pub documents: Vec<(u64, CorpusDocument)>,
    /// Pass as `after` to read the next page; `None` when there is no further visible entry.
    pub next_after: Option<u64>,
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
        let mut entries = std::collections::BTreeMap::new();
        let Some(start) = after.checked_add(1) else {
            return Ok(entries);
        };
        for &(branch, at) in &self.lineage {
            let low = revised(&named(SEQUENCE_ENTRY, branch, &entry_id(name, start)), 0);
            let high = revised(
                &named(SEQUENCE_ENTRY, branch, &entry_id(name, u64::MAX)),
                RevSeq::MAX,
            );
            for entry in self.inner.range(&self.keys[CORPUS], low..=high) {
                let (key, value) = entry.into_inner()?;
                let revision = RevSeq::from_be_bytes(crate::number(&key[41..])?);
                if revision > at {
                    continue;
                }
                let number = u64::from_be_bytes(crate::number(&key[33..41])?);
                entries.insert(number, value.to_vec());
            }
        }
        Ok(entries)
    }

    /// Visible documents of a sequence with a number above `after`, at most `limit`.
    /// A number whose document was removed, or is outside this context, is skipped.
    pub fn corpus_sequence(&self, name: &str, after: u64, limit: usize) -> Result<SequencePage> {
        check_name(name)?;
        if limit == 0 {
            return Err(Error::Invalid("sequence limit must be at least 1"));
        }
        let mut page = SequencePage::default();
        for (number, key) in self.sequence_entries(name, after)? {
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

    /// Every number of a sequence in this view with the key that took it, for export.
    pub fn sequence_numbers(&self, name: &str) -> Result<(u64, Vec<(u64, String)>)> {
        check_name(name)?;
        let entries = self
            .sequence_entries(name, 0)?
            .into_iter()
            .map(|(number, key)| {
                String::from_utf8(key)
                    .map(|key| (number, key))
                    .map_err(|_| Error::Corrupt("sequence entry key is not UTF-8"))
            })
            .collect::<Result<Vec<_>>>()?;
        Ok((self.sequence_last(name)?, entries))
    }

    /// Names of the sequences visible in this view.
    pub fn sequence_names(&self) -> Result<Vec<String>> {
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

impl Vault {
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
