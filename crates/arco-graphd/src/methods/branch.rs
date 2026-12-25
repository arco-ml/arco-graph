//! Branches and scopes: list, fork, merge, discard, pin, diff and prune branches; register a
//! named scope.
use arco_core::Windowed;
use arco_proto::{BranchId, BranchPolicy, RevSeq, Uid};
use serde::Deserialize;
use serde_json::{Value, json};

use super::catalog::input_schema;
use super::{Access, Method, Run, ViewCall};
use crate::Result;
use crate::limits::Limits;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Scope {
    #[serde(rename = "vault")]
    _vault: String,
    name: String,
}

pub(super) const SCOPE_REGISTER: Method = Method {
    name: "scope_register",
    description: "Register a named scope for an authorized operator",
    access: Access::Manage,
    required: &["name"],
    optional: &[],
    schema: None,
    federation: false,
    run: Run::View(scope_register),
};

fn scope_register(call: &ViewCall<'_>, parameters: Value) -> Result<Value> {
    let p: Scope = serde_json::from_value(parameters)?;
    Ok(json!({"scope":call.vault().register_scope(&p.name)?}))
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
enum BranchAction {
    List,
    Fork {
        branch: BranchId,
        name: String,
        premise: String,
        anchor_uid: Option<Uid>,
        policy: Option<BranchPolicy>,
    },
    Merge {
        branch: BranchId,
    },
    Discard {
        branch: BranchId,
        outcome: String,
    },
    Pin {
        branch: BranchId,
        revision: RevSeq,
    },
    Diff {
        branch: BranchId,
        revision: RevSeq,
        against_branch: BranchId,
        against_revision: Option<RevSeq>,
    },
    Prune {
        branch: BranchId,
        keep_last_revs: u64,
        keep_duration_ms: u64,
    },
}

impl BranchAction {
    /// The permission of each action: the one table for `branch_control`.
    fn access(&self) -> Access {
        match self {
            Self::List | Self::Diff { .. } => Access::Read,
            Self::Fork { .. } | Self::Merge { .. } | Self::Discard { .. } | Self::Pin { .. } => {
                Access::Write
            }
            Self::Prune { .. } => Access::Manage,
        }
    }
}

/// Each action with its required and optional parameters, for the input schema.
const ACTIONS: &[(&str, &[&str], &[&str])] = &[
    ("list", &[], &[]),
    (
        "fork",
        &["branch", "name", "premise"],
        &["anchor_uid", "policy"],
    ),
    ("merge", &["branch"], &[]),
    ("discard", &["branch", "outcome"], &[]),
    ("pin", &["branch", "revision"], &[]),
    (
        "diff",
        &["branch", "revision", "against_branch"],
        &["against_revision"],
    ),
    (
        "prune",
        &["branch", "keep_last_revs", "keep_duration_ms"],
        &[],
    ),
];

pub(super) const CONTROL: Method = Method {
    name: "branch_control",
    description: "List, fork, merge, discard, pin, diff or prune branches",
    access: Access::PerAction,
    required: &["action"],
    optional: &[],
    schema: Some(branch_schema),
    federation: false,
    run: Run::View(control),
};

/// One variant per action, each with its own required and optional parameters, and the full
/// field list at the top so MCP clients can discover it.
fn branch_schema(schema: &mut Value, _: &Limits) {
    let variants = ACTIONS
        .iter()
        .map(|(action, required, optional)| {
            let fields = std::iter::once("action")
                .chain(required.iter().copied())
                .collect::<Vec<_>>();
            let mut variant = input_schema(&fields, optional);
            variant["properties"]["action"] = json!({"type":"string", "const":action});
            variant
        })
        .collect::<Vec<_>>();
    let fields = ACTIONS
        .iter()
        .flat_map(|(_, required, optional)| required.iter().chain(*optional).copied())
        .collect::<Vec<_>>();
    *schema = input_schema(&["action"], &fields);
    schema["properties"]["action"] =
        json!({"type":"string","enum":ACTIONS.iter().map(|(name,_,_)| name).collect::<Vec<_>>()});
    schema["oneOf"] = Value::Array(variants);
}

fn control(call: &ViewCall<'_>, parameters: Value) -> Result<Value> {
    let action: BranchAction = serde_json::from_value(parameters)?;
    action.access().check(call.call.permission)?;
    if action.access() != Access::Read {
        crate::cli::layer::writable(call.call.service, call.call.session, call.call.vault)?;
    }
    let (vault, context) = (call.vault(), call.context());
    match action {
        BranchAction::List => {
            // R-015: a restore that stopped halfway says so (`incomplete`).
            let records = vault.branches_for(context)?;
            let mut listed = Vec::with_capacity(records.len());
            for record in &records {
                let mut item = serde_json::to_value(record)?;
                if arco_doc::incomplete_restore(record) {
                    item["incomplete"] = json!(true);
                }
                listed.push(item);
            }
            Ok(Value::Array(listed))
        }
        BranchAction::Fork {
            branch,
            name,
            premise,
            anchor_uid,
            policy,
        } => {
            let record =
                vault.fork_for_session(branch, &name, &premise, anchor_uid, policy, context)?;
            Ok(serde_json::to_value(record)?)
        }
        BranchAction::Merge { branch } => {
            let record = vault
                .branches_for(context)?
                .into_iter()
                .find(|r| r.branch_id == branch)
                .ok_or("unknown branch")?;
            // coord-01, Q1 (a): a restore that stopped halfway is never merged.
            if arco_doc::incomplete_restore(&record) {
                return Err(format!(
                    "branch {branch} is a restore that stopped before the end: discard it with \
                     branch_control discard and restore the pack again"
                )
                .into());
            }
            vault.snapshot_for(record.parent_branch, None, context)?;
            Ok(json!({"revision":vault.merge(branch)?}))
        }
        BranchAction::Discard { branch, outcome } => {
            vault.snapshot_for(branch, None, context)?;
            Ok(json!({"revision":vault.discard(branch,&outcome)?}))
        }
        BranchAction::Pin { branch, revision } => {
            vault.snapshot_for(branch, Some(revision), context)?;
            vault.pin_rev(branch, revision)?;
            Ok(json!({"revision":revision}))
        }
        BranchAction::Prune {
            branch,
            keep_last_revs,
            keep_duration_ms,
        } => {
            call.call
                .service
                .history_may_shrink(call.call.vault, "branch_control prune")?;
            vault.snapshot_for(branch, None, context)?;
            let result = vault.prune_window(
                branch,
                Windowed {
                    keep_last_revs,
                    keep_duration_ms,
                },
            )?;
            Ok(
                json!({"min_available":result.min_available,"removed_versions":result.removed_versions}),
            )
        }
        BranchAction::Diff {
            branch,
            revision,
            against_branch,
            against_revision,
        } => {
            let a = vault.snapshot_for(branch, Some(revision), context)?;
            let b = vault.snapshot_for(against_branch, against_revision, context)?;
            Ok(serde_json::to_value(a.diff(&b)?)?)
        }
    }
}
