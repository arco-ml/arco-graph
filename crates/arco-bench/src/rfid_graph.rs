use std::{collections::BTreeMap, path::Path, time::Instant};

use arco_core::{PersistMode, Vault};
use arco_proto::{
    AccessRing, BranchId, EdgeCitation, Endpoint, LineRange, NewEdge, NewNode, ReadContext,
    SourcedBatch, SourcedEdge, Uid,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const LABELS: [&str; 5] = [
    "Orologio RFID",
    "ESP32 DevKit",
    "OLED SH1106",
    "MFRC522",
    "KY-012",
];
const BUSES: [(&str, &str); 3] = [
    ("pilota_via_i2c", "I2C"),
    ("comunica_via_spi", "SPI"),
    ("pilota_via_gpio", "Signal"),
];

fn extract(text: &str) -> Result<[LineRange; 4]> {
    let overview = text
        .lines()
        .enumerate()
        .find(|(_, line)| {
            line.trim()
                .starts_with("- **ESP32** come microcontrollore principale")
        })
        .ok_or("ESP32 project role not found")?;
    let role_line = u32::try_from(overview.0 + 1)?;

    let mut lines = text.lines().enumerate();
    let mut table = lines
        .by_ref()
        .skip_while(|(_, line)| *line != "### Tabella Collegamenti")
        .skip(1);
    let header = table.by_ref().find(|(_, line)| !line.trim().is_empty());
    if !header
        .is_some_and(|(_, line)| line.starts_with("| Componente | Pin | ESP32 GPIO | Funzione |"))
    {
        return Err("wiring table header not found".into());
    }
    if !table
        .next()
        .is_some_and(|(_, line)| line.starts_with("|---"))
    {
        return Err("missing wiring table separator".into());
    }
    let mut component = "";
    let mut evidence: BTreeMap<&str, LineRange> = BTreeMap::new();
    for (index, line) in table.take_while(|(_, line)| line.starts_with('|')) {
        let cells: Vec<_> = line.trim_matches('|').split('|').map(str::trim).collect();
        let Some(row) = cells.first() else { continue };
        if let Some(label) = row
            .strip_prefix("**")
            .and_then(|label| label.strip_suffix("**"))
        {
            component = label;
            continue;
        }
        let Some(slot) = LABELS[2..].iter().position(|label| *label == component) else {
            continue;
        };
        let Some(function) = cells.get(3) else {
            return Err("incomplete wiring row".into());
        };
        if !cells[2].starts_with("GPIO") || !function.starts_with(BUSES[slot].1) {
            continue;
        }
        let at = u32::try_from(index + 1)?;
        evidence
            .entry(component)
            .and_modify(|lines| lines.last = at)
            .or_insert(LineRange {
                first: at,
                last: at,
            });
    }
    let relation = |label| {
        evidence
            .get(label)
            .copied()
            .ok_or("missing evidence for wiring relation")
    };
    Ok([
        LineRange {
            first: role_line,
            last: role_line,
        },
        relation(LABELS[2])?,
        relation(LABELS[3])?,
        relation(LABELS[4])?,
    ])
}

fn batch(document: Uid, text: &str, ring: AccessRing, scope_id: u32) -> Result<SourcedBatch> {
    let evidence = extract(text)?;
    let nodes = LABELS
        .into_iter()
        .enumerate()
        .map(|(index, label)| NewNode {
            status: Default::default(),
            horizon: 0,
            kind: if index == 0 { "project" } else { "component" }.into(),
            original: label.as_bytes().to_vec(),
            access_ring: ring,
            scope_id,
            key: None,
        })
        .collect();
    let edges = std::iter::once(("usa", 0, 1))
        .chain(
            BUSES
                .into_iter()
                .enumerate()
                .map(|(index, (predicate, _))| (predicate, 1, index + 2)),
        )
        .zip(evidence)
        .map(|((predicate, source, target), lines)| SourcedEdge {
            edge: NewEdge {
                properties: Default::default(),
                source: Endpoint::New(source),
                predicate: predicate.into(),
                target: Endpoint::New(target),
            },
            lines,
        })
        .collect();
    Ok(SourcedBatch {
        document,
        nodes,
        edges,
    })
}

#[derive(PartialEq, Eq)]
struct Relation {
    source: String,
    predicate: &'static str,
    target: String,
    citation: EdgeCitation,
}

fn query(
    vault: &Vault,
    branch: BranchId,
    project: Uid,
    context: &ReadContext,
) -> Result<Vec<Relation>> {
    let view = vault.snapshot_for(branch, None, context)?;
    let label = |uid| -> Result<String> {
        Ok(String::from_utf8(
            view.original(uid)?.ok_or("missing component label")?,
        )?)
    };
    let mut result = Vec::new();
    for controller in view.outgoing(project, "usa")? {
        result.push(Relation {
            source: label(project)?,
            predicate: "usa",
            target: label(controller)?,
            citation: view
                .edge_citation(project, "usa", controller)?
                .ok_or("missing project citation")?,
        });
        for (predicate, _) in BUSES {
            for target in view.outgoing(controller, predicate)? {
                result.push(Relation {
                    source: label(controller)?,
                    predicate,
                    target: label(target)?,
                    citation: view
                        .edge_citation(controller, predicate, target)?
                        .ok_or("missing bus citation")?,
                });
            }
        }
    }
    Ok(result)
}

fn open(path: &Path) -> Result<Vault> {
    if !path.join("version").is_file() {
        return Err("path must point to an existing Fjall vault".into());
    }
    Ok(Vault::open(path, PersistMode::Buffer)?)
}

fn context() -> ReadContext {
    ReadContext {
        max_ring: AccessRing::Secret,
        allowed_scopes: vec![],
    }
}

pub(crate) fn run_query(path: &Path, branch: BranchId, project: Uid) -> Result<()> {
    let vault = open(path)?;
    print_relations(query(&vault, branch, project, &context())?);
    Ok(())
}

pub(crate) fn run(path: &Path, parent: BranchId, document: Uid, fork: bool) -> Result<()> {
    let context = context();
    let vault = open(path)?;
    let started = Instant::now();
    let view = vault.snapshot_for(parent, None, &context)?;
    let envelope = view.node(document)?.ok_or("document not visible")?;
    let bytes = view.original(document)?.ok_or("missing original")?;
    let read = started.elapsed();
    let started = Instant::now();
    let input = batch(
        document,
        std::str::from_utf8(&bytes)?,
        envelope.access_ring,
        envelope.scope_id,
    )?;
    let extraction = started.elapsed();
    drop(view);
    let branch = if fork {
        vault
            .fork_for_node(
                parent,
                "rfid-evidence-pilot",
                "Verifica delle relazioni ESP32 con citazioni",
                document,
                None,
            )?
            .branch_id
    } else {
        parent
    };
    let started = Instant::now();
    let (commit, written) = vault.graph_put_sourced_batch_on(branch, input)?;
    let write = started.elapsed();
    let mut persisted = None;
    if written {
        let started = Instant::now();
        vault.flush()?;
        persisted = Some(started.elapsed());
    }
    drop(vault);

    let vault = open(path)?;
    let restricted = envelope.access_ring > AccessRing::Public || envelope.scope_id != 0;
    if restricted && vault.snapshot_on(branch, None).is_ok() {
        return Err("restricted corpus unexpectedly visible to a public context".into());
    }
    let view = vault.snapshot_for(branch, None, &context)?;
    let head = view.revision();
    let visible_nodes = view.visible_mask()?.len();
    drop(view);
    let project = *commit.nodes.first().ok_or("missing project UID")?;
    let mut samples = Vec::with_capacity(100);
    let mut expected = None;
    for _ in 0..100 {
        let started = Instant::now();
        let rows = query(&vault, branch, project, &context)?;
        samples.push(started.elapsed());
        if rows.len() != 4 || rows.iter().any(|row| row.citation.document != document) {
            return Err("unexpected relation or source".into());
        }
        if let Some(previous) = &expected {
            if previous != &rows {
                return Err("query results changed across repetitions".into());
            }
        } else {
            expected = Some(rows);
        }
    }
    let [p50, p95, p99] = crate::compression::percentiles(samples);
    println!(
        "branch={branch} receipt_revision={} head={head} project={project} written={written} added_nodes={} visible_nodes={visible_nodes} relations=4",
        commit.revision,
        commit.nodes.len()
    );
    println!(
        "read_us={} extract_us={} commit_us={} flush_us={} query_p50_ms={p50:.3} query_p95_ms={p95:.3} query_p99_ms={p99:.3}",
        read.as_micros(),
        extraction.as_micros(),
        write.as_micros(),
        persisted.map_or(0, |v| v.as_micros())
    );
    print_relations(expected.ok_or("missing query result")?);
    Ok(())
}

fn print_relations(rows: Vec<Relation>) {
    for row in rows {
        println!(
            "{} -> {} -> {} | document={} branch={} revision={} lines={}-{}",
            row.source,
            row.predicate,
            row.target,
            row.citation.document,
            row.citation.branch,
            row.citation.revision,
            row.citation.lines.first,
            row.citation.lines.last
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{LineRange, extract};

    const FIXTURE: &str = "# Test
- **ESP32** come microcontrollore principale del test
### Tabella Collegamenti

| Componente | Pin | ESP32 GPIO | Funzione | Note |
|---|---|---|---|---|
| **OLED SH1106** |||||
| VCC | - | 3.3V | Alimentazione | |
| SDA | - | GPIO4 | I2C Data | |
| SCL | - | GPIO5 | I2C Clock | |
| **MFRC522** |||||
| SCK | - | GPIO6 | SPI Clock | |
| MOSI | - | GPIO7 | SPI Data Out | |
| **KY-012** |||||
| S | - | GPIO8 | Signal | |

| S | - | GPIO9 | Signal | |
";

    #[test]
    fn extracts_only_documented_signals_and_keeps_original_line_numbers() {
        assert_eq!(
            extract(FIXTURE).unwrap(),
            [
                LineRange { first: 2, last: 2 },
                LineRange { first: 9, last: 10 },
                LineRange {
                    first: 12,
                    last: 13
                },
                LineRange {
                    first: 15,
                    last: 15
                },
            ]
        );
        assert!(extract(&FIXTURE.replace("SPI", "sconosciuto")).is_err());
        assert!(extract(&FIXTURE.replace("GPIO8", "3.3V")).is_err());
    }
}
