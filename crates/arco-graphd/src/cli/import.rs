//! `cli import`: extract a file with the vault's profile and write it with `corpus_import`.
use std::{fs, path::Path};

use arco_core::CorpusInput;
use arco_doc::{Format, extract_with_profile};
use arco_proto::BranchId;
use serde_json::json;

use super::{parse_ring, print};
use crate::service::{Result, Service, Session};

pub(super) fn run(service: &Service, session: &Session, args: &[String]) -> Result<()> {
    let [vault, branch, key, path, ring, scope] = args else {
        return Err("import expects VAULT BRANCH KEY FILE RING SCOPE".into());
    };
    let permission = session.permission(vault)?;
    if !permission.write {
        return Err("write permission required".into());
    }
    let path = Path::new(path);
    let format = Format::for_path(path).ok_or("unsupported document format")?;
    let title = path
        .file_stem()
        .and_then(|name| name.to_str())
        .ok_or("missing UTF-8 title")?;
    let original = fs::read(path)?;
    let (segments, claims) =
        extract_with_profile(format, title, &original, service.extraction_profile(vault)?)?;
    let document = CorpusInput {
        key: key.clone(),
        title: title.into(),
        original,
        ring: parse_ring(ring)?,
        scope: scope.parse()?,
        segments,
        claims,
    };
    print(service.execute(
        session,
        "corpus_import",
        json!({"vault":vault,"branch":branch.parse::<BranchId>()?,"document":document,"document_format":format}),
    )?);
    Ok(())
}
