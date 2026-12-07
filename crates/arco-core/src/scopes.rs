use std::collections::BTreeSet;

use arco_proto::{BranchRecord, ScopeId};
use fjall::Readable;

use crate::storage::{BRANCHES, META};
use crate::{ArchiveError, Error, Result, Vault, aligned, counter, number, text};

const NEXT_SCOPE: &str = "next_scope";
const SCOPES: &str = "ks_scopes";

fn name_key(name: &str) -> Vec<u8> {
    [&[0][..], name.as_bytes()].concat()
}

fn id_key(id: ScopeId) -> [u8; 5] {
    let [a, b, c, d] = id.to_be_bytes();
    [1, a, b, c, d]
}

impl Vault {
    pub fn scope_name(&self, scope: ScopeId) -> Result<Option<String>> {
        if scope == 0 {
            return Ok(Some("global".into()));
        }
        self.db
            .snapshot()
            .get(&self.keys[SCOPES], id_key(scope))?
            .map(|bytes| {
                String::from_utf8(bytes.to_vec()).map_err(|_| Error::Corrupt("invalid scope name"))
            })
            .transpose()
    }

    /// Every registered scope, in ascending order (the global scope 0 is implicit).
    pub fn scope_ids(&self) -> Result<Vec<ScopeId>> {
        let mut ids = Vec::new();
        for entry in self.db.snapshot().prefix(&self.keys[SCOPES], [1]) {
            let key = entry.key()?;
            let id: [u8; 4] = key[1..]
                .try_into()
                .map_err(|_| Error::Corrupt("invalid scope key"))?;
            ids.push(ScopeId::from_be_bytes(id));
        }
        Ok(ids)
    }

    pub fn find_scope(&self, name: &str) -> Result<Option<ScopeId>> {
        let name = text::canonical_label(name.trim());
        if name == "global" {
            return Ok(Some(0));
        }
        self.db
            .snapshot()
            .get(&self.keys[SCOPES], name_key(&name))?
            .map(|bytes| number(&bytes).map(ScopeId::from_be_bytes))
            .transpose()
    }

    pub fn register_scope(&self, name: &str) -> Result<ScopeId> {
        let name = text::canonical_label(name.trim());
        if name == "global" {
            return Ok(0);
        }
        if name.is_empty() || name.len() > 1024 {
            return Err(Error::Invalid("invalid scope name"));
        }
        let _turn = self.writer.lock()?;
        let snapshot = self.db.snapshot();
        if let Some(id) = snapshot.get(&self.keys[SCOPES], name_key(&name))? {
            return Ok(ScopeId::from_be_bytes(number(&id)?));
        }
        let mut in_use = BTreeSet::new();
        for entry in snapshot.iter(&self.keys[BRANCHES]) {
            let branch = rkyv::from_bytes::<BranchRecord, ArchiveError>(&aligned(&entry.value()?))?;
            in_use.extend(branch.required_scopes);
        }
        let mut id = ScopeId::from_be_bytes(counter(&snapshot, &self.keys, NEXT_SCOPE)?);
        while in_use.contains(&id) || snapshot.contains_key(&self.keys[SCOPES], id_key(id))? {
            id = id.checked_add(1).ok_or(Error::Exhausted(NEXT_SCOPE))?;
        }
        let next = id.checked_add(1).ok_or(Error::Exhausted(NEXT_SCOPE))?;
        let mut batch = self.db.batch().durability(Some(self.durability));
        batch.insert(
            &self.keys[SCOPES],
            name_key(&name),
            id.to_be_bytes().to_vec(),
        );
        batch.insert(&self.keys[SCOPES], id_key(id), name.into_bytes());
        batch.insert(&self.keys[META], NEXT_SCOPE, next.to_be_bytes().to_vec());
        batch.commit()?;
        Ok(id)
    }
}
