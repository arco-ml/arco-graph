//! `cli sync`: keep one Markdown file and one document key in step, once or every few seconds.
use std::{path::Path, time::Duration};

use arco_doc::{SyncBinding, sync_markdown_with_profiles};
use arco_proto::{BranchId, ScopeId};

use super::{parse_ring, print};
use crate::service::{self, Result, Service, Session};

pub(super) fn run(service: &Service, session: &Session, args: &[String]) -> Result<()> {
    let [name, branch, key, path, state, ring, scope, rest @ ..] = args else {
        return Err("sync expects VAULT BRANCH KEY FILE STATE RING SCOPE [SECONDS]".into());
    };
    let interval = match rest {
        [] => None,
        [seconds] => {
            let seconds: u64 = seconds.parse()?;
            if !(1..=300).contains(&seconds) {
                return Err("sync interval must be 1–300 seconds".into());
            }
            Some(Duration::from_secs(seconds))
        }
        _ => return Err("unexpected sync arguments".into()),
    };
    let branch = branch.parse::<BranchId>()?;
    let scope = scope.parse::<ScopeId>()?;
    let ring = parse_ring(ring)?;
    let permission = session.permission(name)?;
    if !permission.manage || !permission.write {
        return Err("sync requires management and write permission".into());
    }
    crate::cli::layer::writable(service, session, name)?;
    let mounted = service.vault(session, name)?;
    let profile = service.extraction_profile(name)?;
    let references = service.document_reference_profile(name)?;
    loop {
        let outcome = sync_markdown_with_profiles(
            &mounted.vault,
            &service::session_context(&mounted.vault, permission)?,
            SyncBinding {
                branch,
                key,
                path: Path::new(path),
                state_path: Path::new(state),
                ring,
                scope,
            },
            profile,
            references,
        )?;
        print(serde_json::to_value(&outcome)?);
        if outcome == arco_doc::SyncOutcome::Conflict {
            return Err("concurrent document edits require reconciliation".into());
        }
        let Some(delay) = interval else { break };
        std::thread::sleep(delay);
    }
    Ok(())
}
