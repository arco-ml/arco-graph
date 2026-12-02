use std::io::{self, Write};
use std::path::Path;

use arco_core::{PersistMode, Vault};
use arco_proto::{Endpoint, GraphBatch, NewEdge, NewNode};

pub fn run(path: &Path, mode: &str) -> Result<(), Box<dyn std::error::Error>> {
    let mode = match mode {
        "sync-all" => PersistMode::SyncAll,
        "sync-data" => PersistMode::SyncData,
        _ => return Err("unsupported crash worker mode".into()),
    };
    let vault = Vault::open(path, mode)?;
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
