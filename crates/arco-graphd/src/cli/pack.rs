//! `cli export` and `cli restore`: a branch to and from an `.arcopack` file.
use std::{fs, io::Write, path::Path};

use arco_doc::{ScopeMapping, export_pack, import_pack};
use arco_proto::BranchId;
use serde_json::json;

use super::print;
use crate::service::{self, Result, Service, Session};

pub(super) fn run(service: &Service, session: &Session, mode: &str, args: &[String]) -> Result<()> {
    let [name, branch, path, extra] = args else {
        return Err("pack command expects VAULT BRANCH FILE NAMESPACE_OR_MAPPING_FILE".into());
    };
    let permission = session.permission(name)?;
    if !permission.manage {
        return Err("management permission required".into());
    }
    let mounted = service.vault(session, name)?;
    let branch = branch.parse::<BranchId>()?;
    match mode {
        "export" => {
            let bytes = export_pack(
                &mounted.vault,
                branch,
                None,
                &service::session_context(&mounted.vault, permission)?,
                extra,
            )?;
            let path = Path::new(path);
            let directory = path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            let mut file = tempfile::NamedTempFile::new_in(directory)?;
            file.write_all(&bytes)?;
            file.as_file().sync_all()?;
            file.persist_noclobber(path)?;
            print(json!({"bytes":bytes.len()}));
        }
        "restore" => {
            if !permission.write {
                return Err("write permission required".into());
            }
            crate::cli::layer::writable(service, session, name)?;
            let map: ScopeMapping = serde_json::from_slice(&fs::read(extra)?)?;
            let context = service::session_context(&mounted.vault, permission)?;
            let imported = import_pack(&mounted.vault, branch, &context, &fs::read(path)?, &map)?;
            let mut answer = serde_json::to_value(imported)?;
            // R-015: earlier restores that stopped halfway, said in plain words too.
            let incomplete: Vec<_> = mounted
                .vault
                .branches_for(&context)?
                .iter()
                .filter(|record| arco_doc::incomplete_restore(record))
                .map(|record| record.branch_id)
                .collect();
            if !incomplete.is_empty() {
                eprintln!(
                    "warning: branches {incomplete:?} are restores that stopped before the end; \
                     discard them with branch_control discard"
                );
                answer["incomplete_restores"] = json!(incomplete);
            }
            print(answer);
        }
        _ => unreachable!("validated pack command"),
    }
    Ok(())
}
