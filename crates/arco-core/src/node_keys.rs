//! Stable keys of native graph nodes (K1 of docs/micropiano_conoscenza-condivisa.md).
//!
//! A key `<progetto>:<tipo>/<nome>` is given when the node is created and never changes. The
//! node envelope keeps its stored form, so the key lives in two corpus series with the layout
//! of document versions (`[tag][branch][id]` and a revision suffix): branch inheritance,
//! retention and merges treat them like any other corpus series. A key, once taken, stays
//! taken: renaming means a new node with a new key (choice S2).

use arco_proto::Uid;
use fjall::OwnedWriteBatch;

use crate::sequence::named;
use crate::storage::{CORPUS, Keyspaces, revised};
use crate::{Error, GraphSnapshot, Result, Vault};

impl Vault {
    /// Read-only application preflight using the writer's exact reservation checks,
    /// including hidden/deleted keys and case-folded keys in a shared zone. No UID or
    /// hidden content is returned and nothing is reserved against concurrent writers.
    pub fn check_new_node_keys_on(&self, branch: u64, keys: &[String]) -> Result<()> {
        let base = GraphSnapshot::open(self.db.snapshot(), &self.keys, branch, None)?;
        check_new(
            &base,
            keys.iter().map(String::as_str),
            self.ring_ceiling.is_some(),
        )
    }
}

/// Key → UID: the UID of the node that took the key, big endian.
pub(crate) const NODE_KEY: u8 = 17;
/// UID → key: the key of the node, UTF-8.
pub(crate) const KEY_OF_NODE: u8 = 18;
/// Longest node key, in bytes.
pub const NODE_KEY_BYTES: usize = 512;

fn key_id(key: &str) -> [u8; 32] {
    *blake3::hash(format!("node key:{key}").as_bytes()).as_bytes()
}

/// K3 (coord-01, d556419a): in a shared zone two keys that differ only by case are one file on
/// Windows, so the zone also records the key in lowercase, in the same series under another
/// hash, and refuses a second key with the same lowercase form.
fn folded_id(key: &str) -> [u8; 32] {
    *blake3::hash(format!("node key folded:{}", key.to_lowercase()).as_bytes()).as_bytes()
}

fn uid_id(uid: Uid) -> [u8; 32] {
    let mut id = [0; 32];
    id[24..].copy_from_slice(&uid.to_be_bytes());
    id
}

pub(crate) fn label(part: &str) -> bool {
    part.bytes()
        .next()
        .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && part.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.')
        })
}

/// The agreed form: a project and a type in lowercase ASCII, then a name of NFC text without
/// spaces or control characters.
pub fn check_node_key(key: &str) -> Result<()> {
    check(key)
}

pub(crate) fn check(key: &str) -> Result<()> {
    let invalid =
        Error::Invalid("a node key needs the form <progetto>:<tipo>/<nome>, NFC, without spaces");
    if key.is_empty() || key.len() > NODE_KEY_BYTES {
        return Err(invalid);
    }
    let Some((project, rest)) = key.split_once(':') else {
        return Err(invalid);
    };
    let Some((kind, name)) = rest.split_once('/') else {
        return Err(invalid);
    };
    if !label(project)
        || !label(kind)
        || name.is_empty()
        || name.chars().any(|c| c.is_whitespace() || c.is_control())
        || crate::text::canonical_label(key) != key
    {
        return Err(invalid);
    }
    Ok(())
}

/// Check the keys of a batch against the view it writes on and against each other.
pub(crate) fn check_new<'a>(
    base: &GraphSnapshot<'_>,
    keys: impl Iterator<Item = &'a str>,
    shared_zone: bool,
) -> Result<()> {
    let mut seen = std::collections::BTreeSet::new();
    let mut folded = std::collections::BTreeSet::new();
    for key in keys {
        check(key)?;
        if !seen.insert(key) || base.node_by_key(key)?.is_some() {
            return Err(Error::Invalid("node key already used"));
        }
        if shared_zone
            && (!folded.insert(key.to_lowercase())
                || base.corpus_version(NODE_KEY, &folded_id(key))?.is_some())
        {
            return Err(Error::Invalid(
                "node key differs only by case from a key already used in this shared zone",
            ));
        }
    }
    Ok(())
}

pub(crate) fn stage(
    batch: &mut OwnedWriteBatch,
    keys: &Keyspaces,
    branch: u64,
    revision: u64,
    uid: Uid,
    key: &str,
    shared_zone: bool,
) {
    if shared_zone {
        batch.insert(
            &keys[CORPUS],
            revised(&named(NODE_KEY, branch, &folded_id(key)), revision),
            uid.to_be_bytes().to_vec(),
        );
    }
    batch.insert(
        &keys[CORPUS],
        revised(&named(NODE_KEY, branch, &key_id(key)), revision),
        uid.to_be_bytes().to_vec(),
    );
    batch.insert(
        &keys[CORPUS],
        revised(&named(KEY_OF_NODE, branch, &uid_id(uid)), revision),
        key.as_bytes().to_vec(),
    );
}

impl GraphSnapshot<'_> {
    /// A key names a node the session may see: outside its rings and scopes, the key is not there.
    fn key_visible(&self, uid: Uid) -> Result<bool> {
        let Some(context) = &self.context else {
            return Ok(true);
        };
        Ok(self
            .stored_node(uid)?
            .is_none_or(|node| crate::acl::node_visible(&node, context)))
    }

    /// The node that took `key` in this view, even if it was later deleted.
    pub fn node_by_key(&self, key: &str) -> Result<Option<Uid>> {
        let Some(bytes) = self.corpus_version(NODE_KEY, &key_id(key))? else {
            return Ok(None);
        };
        let uid = Uid::from_be_bytes(crate::number(&bytes)?);
        Ok(self.key_visible(uid)?.then_some(uid))
    }

    /// Whether some node of this branch took `key`, also one outside the session's rings and
    /// scopes and one deleted since: a key is never free again. Answering true tells a session
    /// that a key it cannot see exists, as a batch refused with «node key already used» does.
    pub fn node_key_taken(&self, key: &str) -> Result<bool> {
        Ok(self.corpus_version(NODE_KEY, &key_id(key))?.is_some())
    }

    /// The stable key of a node, `None` for a node created without one.
    pub fn node_key(&self, uid: Uid) -> Result<Option<String>> {
        let Some(bytes) = self.corpus_version(KEY_OF_NODE, &uid_id(uid))? else {
            return Ok(None);
        };
        if !self.key_visible(uid)? {
            return Ok(None);
        }
        String::from_utf8(bytes.to_vec())
            .map(Some)
            .map_err(|_| Error::Corrupt("node key is not UTF-8"))
    }
}
