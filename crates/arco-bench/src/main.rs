#![forbid(unsafe_code)]

mod compression;
mod crash_worker;
mod g6;
mod graph;
mod motif_cases;
mod r08_retrieval;
mod rfid_graph;

use arco_core::{PersistMode, Vault};
use arco_proto::{Endpoint, GraphBatch, NewEdge, NewNode};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    if let Some(mode) = args.next() {
        if mode == "--g6" {
            return g6::run(args).map_err(|e| e.to_string().into());
        }
        if mode == "--g10" {
            return g6::reopened(args).map_err(|e| e.to_string().into());
        }
        if mode == "--r08-c0" {
            return r08_retrieval::run(args);
        }
        if mode == "--rss-worker" {
            let path = args.next().ok_or("missing RSS worker path")?;
            return graph::idle_probe(path.as_ref());
        }
        let graph_profile = match mode.to_str() {
            Some("--graph") => Some(graph::Profile::AllModes),
            Some("--graph-revisions") => Some(graph::Profile::Revisions {
                trials: 64,
                cross_branch: false,
            }),
            Some("--graph-revision-branches") => Some(graph::Profile::Revisions {
                trials: 64,
                cross_branch: true,
            }),
            Some("--graph-buffer") => Some(graph::Profile::Buffer),
            Some("--graph-buffer-extended") => Some(graph::Profile::BufferExtended),
            Some("--graph-lifecycle") => {
                Some(graph::Profile::lifecycle(graph::Targets::Consecutive))
            }
            Some("--graph-lifecycle-odd") => Some(graph::Profile::lifecycle(graph::Targets::Odd)),
            Some("--graph-lifecycle-spread") => {
                Some(graph::Profile::lifecycle(graph::Targets::Spread))
            }
            _ => None,
        };
        if let Some(mut profile) = graph_profile {
            let mut size = |default| -> Result<usize, Box<dyn std::error::Error>> {
                match args.next() {
                    Some(value) => Ok(value.to_str().ok_or("invalid graph size")?.parse()?),
                    None => Ok(default),
                }
            };
            let nodes = size(1_000_000)?;
            let edges = size(5_000_000)?;
            if let graph::Profile::Lifecycle { trials, .. }
            | graph::Profile::Revisions { trials, .. } = &mut profile
            {
                *trials = size(*trials)?;
                if *trials == 0 {
                    return Err("at least one trial is required".into());
                }
            }
            if args.next().is_some() {
                return Err("unexpected graph profile argument".into());
            }
            return graph::run(nodes, edges, profile);
        }
        if mode == "--rfid-query" {
            let path = args.next().ok_or("missing vault path")?;
            let branch = args.next().ok_or("missing branch")?;
            let project = args.next().ok_or("missing project UID")?;
            if args.next().is_some() {
                return Err("unexpected query argument".into());
            }
            return rfid_graph::run_query(
                path.as_ref(),
                branch.to_str().ok_or("invalid branch")?.parse()?,
                project.to_str().ok_or("invalid project UID")?.parse()?,
            );
        }
        if mode == "--rfid-graph" {
            let path = args.next().ok_or("missing vault path")?;
            let branch = args.next().ok_or("missing branch")?;
            let document = args.next().ok_or("missing document UID")?;
            let fork = match args.next() {
                None => false,
                Some(flag) if flag == "--fork" && args.next().is_none() => true,
                _ => return Err("expected optional --fork".into()),
            };
            return rfid_graph::run(
                path.as_ref(),
                branch.to_str().ok_or("invalid branch")?.parse()?,
                document.to_str().ok_or("invalid document UID")?.parse()?,
                fork,
            );
        }
        if mode == "--motif-cases" {
            if args.next().is_some() {
                return Err("unexpected motif argument".into());
            }
            return motif_cases::run();
        }
        if mode == "--compression" {
            let samples = match args.next() {
                Some(value) => value.to_str().ok_or("invalid sample count")?.parse()?,
                None => 40,
            };
            return compression::run(samples);
        }
        let fanout = match mode.to_str() {
            Some("--crash-worker") => false,
            Some("--crash-worker-fanout") => true,
            _ => return Err("unrecognized command".into()),
        };
        let path = args.next().ok_or("missing crash worker path")?;
        let mode = args.next().ok_or("missing crash worker durability")?;
        return crash_worker::run(
            path.as_ref(),
            mode.to_str().ok_or("invalid durability")?,
            fanout,
        );
    }
    let directory = tempfile::tempdir()?;
    let ids;
    {
        let vault = Vault::open(directory.path(), PersistMode::SyncAll)?;
        ids = vault.graph_put_batch(GraphBatch {
            nodes: ["Una nota", "Una seconda nota"]
                .into_iter()
                .map(|text| NewNode::public("note", text.as_bytes()))
                .collect(),
            edges: vec![NewEdge {
                properties: Default::default(),
                source: Endpoint::New(0),
                predicate: "mentions".into(),
                target: Endpoint::New(1),
            }],
        })?;
    }
    let vault = Vault::open(directory.path(), PersistMode::SyncAll)?;
    let snapshot = vault.snapshot()?;
    let [source, target] = ids.nodes.as_slice() else {
        return Err("unexpected number of node IDs".into());
    };
    if snapshot.revision() != ids.revision
        || !snapshot.outgoing(*source, "mentions")?.contains(*target)
        || !snapshot.incoming(*target, "mentions")?.contains(*source)
    {
        return Err("the reopened snapshot does not contain the committed graph".into());
    }

    println!(
        "Smoke test OK: revision {}, {source} -> {target}, both indexes recovered.",
        ids.revision
    );
    Ok(())
}
