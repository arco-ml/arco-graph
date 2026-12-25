//! `cli derive`: extract a document from the original of a visible node, with the node's
//! classification.
use std::path::Path;

use arco_core::CorpusInput;
use arco_doc::{Format, extract_with_profile, markdown_document_links};
use arco_proto::{BranchId, Uid};
use serde_json::json;

use super::print;
use crate::service::{self, Result, Service, Session};

pub(super) fn run(service: &Service, session: &Session, args: &[String]) -> Result<()> {
    let [name, branch, uid, key, filename] = args else {
        return Err("derive expects VAULT BRANCH ORIGINAL_UID KEY FILENAME".into());
    };
    crate::cli::layer::writable(service, session, name)?;
    let mounted = service.vault(session, name)?;
    let permission = session.permission(name)?;
    if !permission.write {
        return Err("write permission required".into());
    }
    let branch = branch.parse::<BranchId>()?;
    let view = mounted.vault.snapshot_for(
        branch,
        None,
        &service::session_context(&mounted.vault, permission)?,
    )?;
    let uid = uid.parse::<Uid>()?;
    let source = view.node(uid)?.ok_or("source not found")?;
    let original = view.original(uid)?.ok_or("missing original")?;
    let filename = Path::new(filename);
    let title = filename
        .file_stem()
        .and_then(|name| name.to_str())
        .ok_or("missing UTF-8 title")?;
    let format = Format::for_path(filename).ok_or("unsupported document format")?;
    let (segments, claims) =
        extract_with_profile(format, title, &original, service.extraction_profile(name)?)?;
    let links = if format == Format::Markdown {
        markdown_document_links(
            key,
            std::str::from_utf8(&original)?,
            service.document_reference_profile(name)?,
        )
    } else {
        Default::default()
    };
    let (document, written) = mounted.vault.import_document_with_links(
        branch,
        CorpusInput {
            key: key.clone(),
            title: title.into(),
            original,
            ring: source.access_ring,
            scope: source.scope_id,
            segments,
            claims,
        },
        &[],
        links,
    )?;
    print(
        json!({"document":document.uid,"revision":document.revision,"written":written,"claims":document.claims.len(),"segments":document.segments.len()}),
    );
    Ok(())
}
