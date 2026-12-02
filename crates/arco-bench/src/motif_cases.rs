use arco_core::{PersistMode, Vault};
use arco_proto::{Endpoint, GraphBatch, NewEdge, NewNode};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Case {
    label: &'static str,
    kinds: [&'static str; 3],
    relations: [&'static str; 2],
    expected: bool,
}

pub(crate) fn run() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let vault = Vault::open(dir.path(), PersistMode::Buffer)?;
    let cases = [
        Case {
            label: "rfid-detect",
            kinds: ["input", "validation", "outcome"],
            relations: ["checked_by", "returns"],
            expected: true,
        },
        Case {
            label: "cbi-record-check",
            kinds: ["input", "validation", "outcome"],
            relations: ["checked_by", "returns"],
            expected: true,
        },
        Case {
            label: "maui-field-validation",
            kinds: ["input", "validation", "outcome"],
            relations: ["checked_by", "returns"],
            expected: true,
        },
        Case {
            label: "rfid-display-control",
            kinds: ["controller", "interface", "display"],
            relations: ["sends_over", "drives"],
            expected: false,
        },
        Case {
            label: "cbi-record-order",
            kinds: ["record", "record", "record"],
            relations: ["precedes", "precedes"],
            expected: false,
        },
        Case {
            label: "maui-data-binding",
            kinds: ["view", "binding", "property"],
            relations: ["uses", "maps_to"],
            expected: false,
        },
        Case {
            label: "structural-twin-control",
            kinds: ["input", "validation", "outcome"],
            relations: ["checked_by", "returns"],
            expected: false,
        },
    ];
    let mut indexed = Vec::new();
    for case in cases {
        let commit = vault.graph_put_batch(GraphBatch {
            nodes: case
                .kinds
                .into_iter()
                .map(|kind| NewNode::public(kind, case.label.as_bytes()))
                .collect(),
            edges: case
                .relations
                .into_iter()
                .enumerate()
                .map(|(index, predicate)| NewEdge {
                    properties: Default::default(),
                    source: Endpoint::New(index),
                    predicate: predicate.into(),
                    target: Endpoint::New(index + 1),
                })
                .collect(),
        })?;
        let hash = vault.index_motif(0, &commit.nodes, &case.relations)?;
        indexed.push((case, commit.nodes[0], hash));
    }
    let query_hash = indexed[0].2;
    let matches = vault.snapshot()?.motif_roots(query_hash)?;
    let mut counts = [0; 4];
    println!("case,expected,matched");
    for (case, root, _) in indexed {
        let matched = matches.contains(root);
        let slot = match (case.expected, matched) {
            (true, true) => 0,
            (false, true) => 1,
            (true, false) => 2,
            (false, false) => 3,
        };
        counts[slot] += 1;
        println!("{},{},{}", case.label, case.expected, matched);
    }
    let [tp, fp, neg, tn] = counts;
    println!("tp={tp} fp={fp} fn={neg} tn={tn}");
    Ok(())
}
