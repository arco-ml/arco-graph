"""Repeat QC3 over disposable Buffer vaults using the release MCP stdio service.

Build arco-graphd in release and compile r08_payload_inverso.rs against its
Fjall rlib (rustc --edition=2024 -O -L dependency=target/release/deps
--extern fjall=<path to release libfjall-*.rlib> <source> -o <counter>).
Run python3 r08_hub_piccoli_commit.py <counter> and save stdout as JSON.
"""
import argparse
from collections import defaultdict
import hashlib
import json
from pathlib import Path
import platform
import subprocess
import sys
import tempfile

sys.dont_write_bytecode = True
from r08_archi_entranti import ROOT, Server, configuration, create_nodes, edge, require, sample, summarize, traverse


def trial(binary, counter, directory, batch_size, weight):
    config = configuration(directory)
    timings = defaultdict(list)
    sources = []
    with Server(binary, config) as writer:
        target = create_nodes(writer, 1, "target")[0]
        for _ in range(40):
            sources.extend(create_nodes(writer, 1000, "source"))
        require(len(set(sources)) == 40000 and target not in sources, "distinct endpoints")
        previous_revision = None
        for offset in range(0, len(sources), batch_size):
            edges = [edge(uid, target, "points_to") for uid in sources[offset:offset + batch_size]]
            if weight:
                for descriptor in edges:
                    descriptor["weight_cost"] = weight
            result = sample(timings, "write", writer, "graph_put_batch", batch={"nodes": [], "edges": edges})
            rev = result["revision"]
            require(previous_revision is None or rev == previous_revision + 1, "successive commits")
            previous_revision = rev

    with Server(binary, config, "reader") as reader:
        traverse(reader, timings, "first", target, "points_to", "Reverse", sources)
        for i in range(64):
            traverse(reader, timings, "reverse", target, "points_to", "Reverse", sources)
            reply = sample(timings, "point", reader, "graph_get_edge", source=sources[(997 * i) % len(sources)],
                           target=target, predicate="points_to")
            observed = reply["edge"]
            require((observed["status"], observed["confidence"], observed["weight_cost"]) ==
                    ("Extracted", 100, weight), "point lookup and weight")

    vault_path = Path(directory) / "vault"
    stats = subprocess.check_output([counter, vault_path, str(target)], text=True)
    rows, key_bytes, value_bytes = map(int, stats.split())
    commits = len(sources) // batch_size
    require(len(timings["write"]) == rows == commits, "one reverse posting version per commit")
    return {
        "batch_size": batch_size, "commits": commits, "weight_cost": weight,
        "first_reverse_ms": round(timings.pop("first")[0], 4),
        "sum_of_write_call_latencies_ms": round(sum(timings["write"]), 4),
        "timing": summarize(timings),
        "hub_reverse_posting": {"versions": rows, "key_bytes": key_bytes, "value_bytes": value_bytes},
        "peak_writer_mib": writer.peak_mib, "peak_reader_mib": reader.peak_mib,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("counter", type=Path)
    counter = parser.parse_args().counter.resolve(strict=True)
    binary = ROOT / "target/release/arco-graphd"
    trials = []
    for batch_size, weight in [(1000, 0), (4, 0), (4, 2.5), (4, 2.5), (4, 0)]:
        with tempfile.TemporaryDirectory(prefix="arco-hub-qc3-") as directory:
            trials.append(trial(binary, counter, directory, batch_size, weight))
        print(f"Completed {batch_size=} {weight=}", file=sys.stderr, flush=True)
    print(json.dumps({
        "platform": platform.platform(),
        "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
        "script_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        "counter_source_sha256": hashlib.sha256(Path(__file__).with_name("r08_payload_inverso.rs").read_bytes()).hexdigest(),
        "persist_mode": "Buffer", "transport": "MCP stdio",
        "trials": trials,
    }, indent=2))


if __name__ == "__main__":
    main()
