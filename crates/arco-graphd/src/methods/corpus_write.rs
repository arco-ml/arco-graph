//! Writing documents: one with `corpus_import`, several in one revision with
//! `corpus_transaction`. Each document is checked against the call's context, may carry its
//! subject and fields, and may name the active version it expects.
use std::collections::BTreeMap;

use arco_core::{Claim, CorpusInput, DocumentFields, Entity, EntityRef, FieldValue, Segment};
use arco_doc::{Format, markdown_document_links};
use arco_proto::{AccessRing, ReadContext, RevSeq, ScopeId, Uid};
use base64::Engine;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Access, Method, Run, View, ViewCall};
use crate::Result;
use crate::limits::Limits;
use crate::service::Service;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    #[serde(flatten)]
    view: View,
    document: DocumentInput,
    document_format: Option<Format>,
    #[serde(default)]
    entity_refs: Vec<EntityRef>,
    #[serde(default)]
    expected: Option<ExpectedVersion>,
}

/// One document of `corpus_transaction`, with the fields `corpus_import` takes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Operation {
    document: DocumentInput,
    document_format: Option<Format>,
    #[serde(default)]
    entity_refs: Vec<EntityRef>,
    #[serde(default)]
    expected: Option<ExpectedVersion>,
    /// Number this new document with the next value of the named sequence (`{n}` in its key).
    #[serde(default)]
    sequence: Option<String>,
}

#[derive(Deserialize)]
struct Transaction {
    #[serde(flatten)]
    view: View,
    operations: Vec<Operation>,
    /// Documents read but not written, checked in the writer's turn (from G1/G2).
    #[serde(default)]
    guards: Vec<GuardInput>,
}

/// A guard: a document read without writing it (`key` and `expected`, from G1/G2), or a
/// `corpus_select` read with the revision of its first page (`select` and `revision`, G11).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GuardInput {
    key: Option<String>,
    expected: Option<ExpectedVersion>,
    select: Option<SelectInput>,
    revision: Option<RevSeq>,
}

/// The question of a select guard: `kind` and `where` as in `corpus_select`, every page.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SelectInput {
    kind: String,
    #[serde(rename = "where")]
    condition: Option<arco_core::Condition>,
}

enum GuardKind {
    Key(arco_core::Guard),
    Select(arco_core::SelectGuard),
}

impl GuardInput {
    fn into_guard(self) -> Result<GuardKind> {
        match self {
            Self {
                key: Some(key),
                expected: Some(expected),
                select: None,
                revision: None,
            } => Ok(GuardKind::Key(arco_core::Guard {
                key,
                expected: expected.into(),
            })),
            Self {
                key: None,
                expected: None,
                select: Some(select),
                revision: Some(revision),
            } => Ok(GuardKind::Select(arco_core::SelectGuard {
                kind: select.kind,
                condition: select.condition,
                revision,
            })),
            _ => Err("a guard has key and expected, or select and revision".into()),
        }
    }
}

/// `expected`: the UID of the active version, or "absent" for a key with no active version.
#[derive(Deserialize, Clone, Copy)]
#[serde(untagged)]
enum ExpectedVersion {
    Version(Uid),
    Word(ExpectedWord),
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum ExpectedWord {
    Absent,
}

impl From<ExpectedVersion> for arco_core::Expected {
    fn from(expected: ExpectedVersion) -> Self {
        match expected {
            ExpectedVersion::Version(uid) => Self::Version(uid),
            ExpectedVersion::Word(ExpectedWord::Absent) => Self::Absent,
        }
    }
}

/// `corpus_import` document: the original travels either as a JSON list of bytes or, more
/// compactly for large originals, as standard base64 in `original_base64`. Up to v0.9.2 unknown
/// fields were ignored, as they were when this was a plain `CorpusInput`; now they are refused, so
/// a misspelt `subject` or `fields` cannot pass as a document without them (G2b).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DocumentInput {
    key: String,
    title: String,
    original: Option<Vec<u8>>,
    original_base64: Option<String>,
    ring: AccessRing,
    scope: ScopeId,
    segments: Vec<Segment>,
    claims: Vec<Claim>,
    /// The entity this document describes (from v0.8.0).
    subject: Option<Entity>,
    /// Fields of the subject: text, integer, boolean or null (from v0.8.0).
    fields: Option<BTreeMap<String, FieldValue>>,
}

impl DocumentInput {
    fn take_fields(&mut self) -> Result<Option<DocumentFields>> {
        match (self.subject.take(), self.fields.take()) {
            (Some(subject), fields) => Ok(Some(DocumentFields {
                subject,
                fields: fields.unwrap_or_default(),
            })),
            (None, None) => Ok(None),
            (None, Some(_)) => Err("document fields need a subject".into()),
        }
    }

    fn into_input(self) -> Result<CorpusInput> {
        let original = match (self.original, self.original_base64) {
            (Some(bytes), None) => bytes,
            (None, Some(text)) => base64::engine::general_purpose::STANDARD
                .decode(text)
                .map_err(|_| "original_base64 is not valid base64")?,
            _ => return Err("document needs exactly one of original and original_base64".into()),
        };
        Ok(CorpusInput {
            key: self.key,
            title: self.title,
            original,
            ring: self.ring,
            scope: self.scope,
            segments: self.segments,
            claims: self.claims,
        })
    }
}

/// Checks one document against the call's context and prepares its explicit Markdown links.
/// E-72d6: in a shared zone a key the export would refuse is refused when it is written. The
/// message does not repeat the key, which may be the secret itself.
pub(super) fn shared_zone_key(service: &Service, vault: &str, key: &str) -> Result<()> {
    let config = service.config.vaults.get(vault).ok_or("unknown vault")?;
    if !config.shared_zone {
        return Ok(());
    }
    match arco_doc::forbidden_key(key, &config.declared_secrets()?) {
        Some(kind) => Err(format!(
            "this key is not allowed in a shared zone ({kind}): nothing was written, choose another key"
        )
        .into()),
        None => Ok(()),
    }
}

/// G8: a finding written in the copy or the notebook of a layer follows its form.
fn finding_form(
    service: &Service,
    vault: &str,
    document: &CorpusInput,
    fields: Option<&DocumentFields>,
) -> Result<()> {
    let kind = arco_doc::key_kind(&document.key);
    let reserved = fields.is_some_and(|fields| {
        arco_doc::APPROVAL_FIELDS
            .iter()
            .any(|name| fields.fields.contains_key(*name))
    });
    if !reserved && kind == arco_doc::KeyKind::Other {
        return Ok(());
    }
    if crate::cli::layer::layer_role(service, vault)?.is_none() {
        return Ok(());
    }
    // Under any key: who writes never says that something was approved.
    if reserved {
        return Err("approval_reserved: only the program writes the field approval".into());
    }
    let Some(rules) = crate::cli::layer::finding_rules(service, vault)? else {
        return Ok(());
    };
    let values = match fields {
        Some(fields) => fields
            .fields
            .iter()
            .map(|(name, value)| Ok((name.clone(), serde_json::to_value(value)?)))
            .collect::<Result<_>>()?,
        None => Default::default(),
    };
    let declared = service
        .config
        .vaults
        .get(vault)
        .ok_or("unknown vault")?
        .declared_secrets()?;
    arco_doc::check_finding(
        &rules,
        &document.key,
        &document.title,
        &String::from_utf8_lossy(&document.original),
        &values,
        &declared,
    )
}

/// G8: in the copy or the notebook of a layer no new key differs only by case from another:
/// on Windows they would be one file of the folder.
fn case_twins(
    service: &Service,
    name: &str,
    vault: &arco_core::Vault,
    context: &ReadContext,
    branch: u64,
    keys: &[&str],
) -> Result<()> {
    if crate::cli::layer::finding_rules(service, name)?.is_none() {
        return Ok(());
    }
    let mut held: std::collections::BTreeMap<String, String> = vault
        .snapshot_for(branch, None, context)?
        .corpus_documents()?
        .into_iter()
        .map(|document| (document.key.to_lowercase(), document.key))
        .collect();
    for key in keys {
        match held.insert(key.to_lowercase(), (*key).to_owned()) {
            Some(other) if other != *key => {
                return Err(format!(
                    "key_rule: note {key}: the key {other} differs from it only by case"
                )
                .into());
            }
            _ => {}
        }
    }
    Ok(())
}

fn document_write(
    service: &Service,
    vault: &str,
    context: &ReadContext,
    mut operation: Operation,
) -> Result<arco_core::DocumentWrite> {
    let fields = operation.document.take_fields()?;
    let document = operation.document.into_input()?;
    shared_zone_key(service, vault, &document.key)?;
    finding_form(service, vault, &document, fields.as_ref())?;
    if document.ring > context.max_ring
        || (document.scope != 0 && !context.allowed_scopes.contains(&document.scope))
    {
        return Err("document classification is outside this context".into());
    }
    let links = if operation.document_format == Some(Format::Markdown) {
        let text = std::str::from_utf8(&document.original)?;
        // Numbered pages are extracted in the writer's turn, from the actual final key.
        // Synthetic keys can change format-dependent recognition (notably TLDR headings).
        if operation.sequence.is_none() {
            Some(markdown_document_links(
                &document.key,
                text,
                service.document_reference_profile(vault)?,
            ))
        } else {
            None
        }
    } else {
        None
    };
    Ok(arco_core::DocumentWrite {
        input: document,
        expected: operation.expected.map(Into::into),
        refs: operation.entity_refs,
        links,
        sequence: operation.sequence,
        fields,
        links_placeholder: None,
    })
}

pub(super) const IMPORT: Method = Method {
    name: "corpus_import",
    description: "Replace one document projection; with expected, only if its active version is still that one",
    access: Access::Write,
    required: &["document"],
    optional: &["branch", "entity_refs", "document_format", "expected"],
    schema: None,
    federation: false,
    run: Run::View(import),
};

fn import(call: &ViewCall<'_>, parameters: Value) -> Result<Value> {
    let p: Document = serde_json::from_value(parameters)?;
    let vault = call.vault();
    p.view.open(vault, call.context())?;
    p.view.current()?;
    let write = document_write(
        call.call.service,
        call.call.vault,
        call.context(),
        Operation {
            document: p.document,
            document_format: p.document_format,
            entity_refs: p.entity_refs,
            expected: p.expected,
            sequence: None,
        },
    )?;
    case_twins(
        call.call.service,
        call.call.vault,
        vault,
        call.context(),
        p.view.branch,
        &[&write.input.key],
    )?;
    let item = vault
        .transact(p.view.branch, vec![write])?
        .pop()
        .ok_or("missing committed corpus document")?;
    let (doc, written) = (item.document, item.written);
    Ok(
        json!({"document":doc.uid,"revision":doc.revision,"written":written,"claims":doc.claims.len()}),
    )
}

pub(super) const TRANSACTION: Method = Method {
    name: "corpus_transaction",
    description: "Write several documents in one revision, all or none; each may name the active version it expects, and guards name documents read but not written",
    access: Access::Write,
    required: &["operations"],
    optional: &["branch", "guards"],
    schema: Some(operations_limit),
    federation: false,
    run: Run::View(transaction),
};

fn operations_limit(schema: &mut Value, limits: &Limits) {
    schema["properties"]["operations"]["maxItems"] = json!(limits.transaction_operations);
    schema["properties"]["guards"]["maxItems"] =
        json!(limits.transaction_operations.saturating_sub(1));
}

/// The fields `corpus_transaction` takes; `context` is taken off by the service before the
/// method runs, and `revision` is refused by the view (writes are on the head).
const TRANSACTION_FIELDS: &[&str] = &["vault", "branch", "revision", "operations", "guards"];

fn transaction(call: &ViewCall<'_>, parameters: Value) -> Result<Value> {
    // `View` is flattened, so serde cannot deny unknown fields here: a misspelt field must not
    // pass silently (a `guard` would be a transaction without guards).
    if let Some(unknown) = parameters.as_object().and_then(|fields| {
        fields
            .keys()
            .find(|key| !TRANSACTION_FIELDS.contains(&key.as_str()))
    }) {
        return Err(format!(
            "corpus_transaction does not take the field {unknown} (it takes vault, branch, context, operations, guards)"
        )
        .into());
    }
    let p: Transaction = serde_json::from_value(parameters)?;
    let vault = call.vault();
    p.view.open(vault, call.context())?;
    p.view.current()?;
    let max = call.limits().transaction_operations;
    if p.operations.is_empty() || p.operations.len() > max {
        return Err(format!("operations must be between 1 and {max}").into());
    }
    if p.operations.len() + p.guards.len() > max {
        return Err(format!("operations and guards together must be at most {max}").into());
    }
    let mut guards = Vec::new();
    let mut selections = Vec::new();
    for guard in p.guards {
        match guard.into_guard()? {
            GuardKind::Key(guard) => guards.push(guard),
            GuardKind::Select(selection) => selections.push(selection),
        }
    }
    let deferred_links: Vec<_> = p
        .operations
        .iter()
        .map(|operation| {
            operation.sequence.is_some() && operation.document_format == Some(Format::Markdown)
        })
        .collect();
    let profile = call
        .call
        .service
        .document_reference_profile(call.call.vault)?;
    let writes = p
        .operations
        .into_iter()
        .map(|operation| {
            document_write(
                call.call.service,
                call.call.vault,
                call.context(),
                operation,
            )
        })
        .collect::<Result<Vec<_>>>()?;
    let keys: Vec<&str> = writes.iter().map(|w| w.input.key.as_str()).collect();
    case_twins(
        call.call.service,
        call.call.vault,
        vault,
        call.context(),
        p.view.branch,
        &keys,
    )?;
    let documents = vault.transact_with_selections_and_links_for(
        p.view.branch,
        Some(call.context()),
        guards,
        selections,
        writes,
        |index, document| {
            if !deferred_links[index] {
                return Ok(None);
            }
            // document_write has already checked UTF-8 before entering the writer's turn.
            let text = std::str::from_utf8(&document.original)
                .map_err(|_| arco_core::Error::Invalid("Markdown document is not UTF-8"))?;
            Ok(Some(markdown_document_links(&document.key, text, profile)))
        },
    )?;
    let written = documents.iter().any(|item| item.written);
    let revision = documents
        .iter()
        .map(|item| item.document.revision)
        .max()
        .unwrap_or_default();
    let documents: Vec<_> = documents
        .into_iter()
        .map(|item| {
            let doc = item.document;
            let mut reply = json!({"key":doc.key,"document":doc.uid,"revision":doc.revision,
                   "written":item.written,"claims":doc.claims.len()});
            if let Some((sequence, number)) = item.number {
                reply["sequence"] = json!(sequence);
                reply["number"] = json!(number);
            }
            reply
        })
        .collect();
    Ok(json!({"revision":revision,"written":written,"documents":documents}))
}
