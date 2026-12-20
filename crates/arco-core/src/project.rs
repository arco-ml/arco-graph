//! K3: the project of a vault (docs/micropiano_k3-e1.md, coord-01 0a583c79 and d556419a).
//!
//! The export of shared knowledge names every key `<project>:…`, so a vault exports only with a
//! project, and never with one made up. The project lives in the vault, as the document
//! `arco-graph/progetto` of the main branch, so it travels with the vault and has a history.
//! Setting it is a management gesture; changing it needs `replace`, and every change writes a
//! numbered line `arco-graph/registro/{n}` in the same transaction. Document keys under
//! `arco-graph/` are kept for this: other writes are refused.

use arco_proto::AccessRing;

use crate::corpus::{CorpusInput, DocumentWrite, Expected};
use crate::{Error, MAIN, Result, Vault};

/// Prefix of the document keys the vault keeps for itself.
pub(crate) const RESERVED: &str = "arco-graph/";
const PROJECT: &str = "arco-graph/progetto";
const REGISTER: &str = "arco-graph/registro/{n}";
const REGISTER_SEQUENCE: &str = "arco-graph/registro";

/// The same project-name grammar for read-only preflight and the management write.
pub fn check_project_name(project: &str) -> Result<()> {
    if !crate::node_keys::label(project) {
        return Err(Error::Invalid(
            "a project is lowercase ASCII letters and digits, with - _ or .",
        ));
    }
    Ok(())
}

/// What `set_project` did.
#[derive(Debug, serde::Serialize, PartialEq, Eq)]
pub struct ProjectChange {
    pub project: String,
    /// The project before, `None` for a vault that had none.
    pub previous: Option<String>,
    /// False when the vault already had this project: nothing was written.
    pub changed: bool,
    /// The number of the register line, when something was written.
    pub register: Option<u64>,
}

fn document(key: &str, title: &str, original: String) -> DocumentWrite {
    DocumentWrite::new(CorpusInput {
        key: key.to_owned(),
        title: title.to_owned(),
        original: original.into_bytes(),
        ring: AccessRing::Public,
        scope: 0,
        segments: vec![],
        claims: vec![],
    })
}

impl Vault {
    /// The project of the vault, `None` when it has none yet.
    pub fn project(&self) -> Result<Option<String>> {
        Ok(self
            .snapshot()?
            .corpus_document(PROJECT)?
            .map(|document| document.title))
    }

    /// Sets the project of the vault. With another project already set, it needs `replace`.
    /// `by` names who did it, for the register line (a session name, never a secret).
    pub fn set_project(&self, project: &str, replace: bool, by: &str) -> Result<ProjectChange> {
        check_project_name(project)?;
        let active = self.snapshot()?.corpus_document(PROJECT)?;
        let previous = active.as_ref().map(|document| document.title.clone());
        if previous.as_deref() == Some(project) {
            return Ok(ProjectChange {
                project: project.to_owned(),
                previous,
                changed: false,
                register: None,
            });
        }
        if previous.is_some() && !replace {
            return Err(Error::Invalid(
                "the vault already has another project: changing it needs replace",
            ));
        }
        let mut current = document(PROJECT, project, project.to_owned());
        current.expected = Some(match &active {
            Some(document) => Expected::Version(document.uid),
            None => Expected::Absent,
        });
        let line = serde_json::json!({"da": previous, "a": project, "sessione": by}).to_string();
        let mut register = document(REGISTER, "cambio di project {n}", line);
        register.sequence = Some(REGISTER_SEQUENCE.to_owned());
        let written = self.transact_kept(MAIN, None, Vec::new(), vec![current, register])?;
        Ok(ProjectChange {
            project: project.to_owned(),
            previous,
            changed: true,
            register: written
                .iter()
                .find_map(|item| item.number.as_ref().map(|(_, n)| *n)),
        })
    }
}
