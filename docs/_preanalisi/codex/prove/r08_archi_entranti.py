"""Misura un hub con 40.000 archi entranti su vault Fjall temporanei, attraverso MCP."""

import hashlib
import json
import platform
import sys
import tempfile
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[4]
sys.dont_write_bytecode = True
sys.path.insert(0, str(ROOT / "crates/arco-bench/scripts"))

from fanout_queries import create_nodes, edge, point, traverse
from review_service import Server, configuration, require, sample, summarize


def trial(binary, directory):
    config = configuration(directory)
    timings = defaultdict(list)
    sources = []
    with Server(binary, config) as writer:
        target = create_nodes(writer, 1, "target")[0]
        for _ in range(40):
            sources.extend(create_nodes(writer, 1000, "source"))
        require(len(set(sources)) == 40000 and target not in sources, "distinct endpoints")
        for offset in range(0, len(sources), 1000):
            edges = [edge(uid, target, "points_to") for uid in sources[offset:offset + 1000]]
            sample(timings, "write_1000", writer, "graph_put_batch", batch={"nodes": [], "edges": edges})

    with Server(binary, config, "reader") as reader:
        traverse(reader, timings, "first_reverse", target, "points_to", "Reverse", sources)
        for i in range(64):
            traverse(reader, timings, "hot_reverse", target, "points_to", "Reverse", sources)
            point(reader, timings, "hot_point", sources[(i * 997) % len(sources)], "points_to", target, True)

    return {
        "first_reverse_ms": round(timings.pop("first_reverse")[0], 4),
        "metrics": summarize(timings),
        "rss_peak_writer_mib": writer.peak_mib,
        "rss_peak_reader_mib": reader.peak_mib,
    }


def main():
    binary = ROOT / "target/release/arco-graphd"
    trials = []
    for _ in range(2):
        with tempfile.TemporaryDirectory(prefix="arco-r08-entranti-") as directory:
            trials.append(trial(binary, directory))
    print(json.dumps({
        "platform": platform.platform(),
        "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
        "script_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        "trials": trials,
    }, indent=2))


if __name__ == "__main__":
    main()
