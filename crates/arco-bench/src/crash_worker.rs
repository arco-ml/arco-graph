use std::io::{self, Write};
use std::path::Path;

use arco_core::{PersistMode, Vault};
use arco_proto::{Endpoint, GraphBatch, NewEdge, NewNode};

pub fn run(path: &Path, mode: &str, fanout: bool) -> Result<(), Box<dyn std::error::Error>> {
    let mode = match mode {
        "sync-all" => PersistMode::SyncAll,
        "sync-data" => PersistMode::SyncData,
        _ => return Err("unsupported crash worker mode".into()),
    };
    let vault = Vault::open(path, mode)?;
    if fanout {
        return compact_fanouts(&vault);
    }
    let root = vault.graph_put_batch(GraphBatch {
        nodes: vec![NewNode::public("root", b"confirmed".as_slice())],
        edges: vec![],
    })?;
    let anchor = root.nodes[0];
    println!("ack {} {anchor}", root.revision);
    io::stdout().flush()?;

    // The parent interrupts this stream. Any surviving later commit must be whole.
    for value in 0_u8..=u8::MAX {
        let batch = GraphBatch {
            nodes: vec![NewNode::public("note", vec![value; 16 * 1024])],
            edges: vec![NewEdge {
                properties: Default::default(),
                source: Endpoint::Existing(anchor),
                predicate: "mentions".into(),
                target: Endpoint::New(0),
            }],
        };
        if value == 0 {
            println!("pending");
            io::stdout().flush()?;
        }
        vault.graph_put_batch(batch)?;
    }
    Ok(())
}

fn compact_fanouts(vault: &Vault) -> Result<(), Box<dyn std::error::Error>> {
    let nodes = vault.graph_put_batch(GraphBatch {
        nodes: (0..256 + 1024)
            .map(|_| NewNode::public("endpoint", b"fixture"))
            .collect(),
        edges: vec![],
    })?;
    let (sources, targets) = nodes.nodes.split_at(256);
    for (index, &source) in sources.iter().enumerate() {
        // The first commit seeds a dense interval. Subsequent sources select
        // alternating sparse subsets of those same targets.
        let stride = if index == 0 { 1 } else { 2 };
        let offset = index.saturating_sub(1) % 2;
        let batch = GraphBatch {
            nodes: vec![],
            edges: targets
                .iter()
                .skip(offset)
                .step_by(stride)
                .map(|&target| NewEdge {
                    properties: Default::default(),
                    source: Endpoint::Existing(source),
                    predicate: "feeds".into(),
                    target: Endpoint::Existing(target),
                })
                .collect(),
        };
        if index == 2 {
            println!("pending");
            io::stdout().flush()?;
        }
        let commit = vault.graph_put_batch(batch)?;
        if index == 1 {
            println!("ack {} {source}", commit.revision);
            io::stdout().flush()?;
        }
    }
    Ok(())
}
