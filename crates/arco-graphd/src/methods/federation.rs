//! Calls between federated services: neighbors across authorities, and the probe a peer uses
//! to confirm a node it was shown. Both are also served on the federation listener.
use serde_json::Value;

use super::{Access, Call, Method, Run, ViewCall};
use crate::Result;
use crate::federation::{Neighbors, NodeRef};

pub(super) const NEIGHBORS: Method = Method {
    name: "graph_federated_neighbors",
    description: "List local and authorized remote outgoing neighbors",
    access: Access::Read,
    required: &["uid", "predicate"],
    optional: &["branch", "revision", "limit"],
    schema: None,
    federation: true,
    run: Run::View(neighbors),
};

fn neighbors(call: &ViewCall<'_>, parameters: Value) -> Result<Value> {
    let federation = call
        .call
        .service
        .config
        .federation
        .as_ref()
        .ok_or("federation is not configured")?;
    let query: Neighbors = serde_json::from_value(parameters)?;
    let view = call
        .vault()
        .snapshot_for(query.branch, query.revision, call.context())?;
    federation.neighbors(
        query,
        &view,
        call.context(),
        &call.call.session.peer_token_files,
    )
}

pub(super) const PROBE: Method = Method {
    name: "graph_federation_probe",
    description: "Confirm a visible node at a pinned revision",
    access: Access::Read,
    required: &["authority", "branch", "revision", "uid"],
    optional: &[],
    schema: None,
    federation: true,
    run: Run::Vault(probe),
};

/// Answers only peer sessions (no write or manage) about nodes of this authority.
fn probe(call: &Call<'_>, parameters: Value) -> Result<Value> {
    let node: NodeRef = serde_json::from_value(parameters)?;
    let permission = call.permission;
    if permission.write
        || permission.manage
        || call
            .service
            .config
            .federation
            .as_ref()
            .is_none_or(|federation| federation.authority() != node.authority())
    {
        return Ok(Value::Null);
    }
    let mounted = call.service.vault(call.session, call.vault)?;
    match mounted
        .vault
        .snapshot_for(node.branch(), Some(node.revision()), &permission.context)
    {
        Ok(view) => node.probe(&view),
        Err(arco_core::Error::Invalid(_) | arco_core::Error::RevisionCompacted { .. }) => {
            Ok(Value::Null)
        }
        Err(error) => Err(error.into()),
    }
}
