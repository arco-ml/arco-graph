#!/usr/bin/env python3
"""Measure a new batch, an approval and its ordinary replay on a disposable vault.

python3 r08_approved_replay.py PATH/TO/arco-graphd --expect baseline|candidate
One MCP stdio writer, Fjall Buffer, no network. Run each binary on a fresh vault.
"""
import argparse
from collections import defaultdict
import hashlib
import json
from pathlib import Path
import platform

from fanout_queries import create_nodes, edge
from review_service import Server, require, run_fixture, sample, summarize

SAMPLES = 64
WIDTH = 128
PREDICATE = "depends"


def measure(binary, config, candidate):
    samples = defaultdict(list)
    with Server(binary, config) as writer:
        sources = create_nodes(writer, SAMPLES + 1, "source")
        targets = create_nodes(writer, WIDTH, "target")
        expected = ("Approved", 92) if candidate else ("Extracted", 100)
        for i, source in enumerate(sources):
            timings = samples if i else defaultdict(list)  # one uncounted warm-up
            edges = [edge(source, uid, PREDICATE) for uid in targets]
            batch = {"nodes": [], "edges": edges}
            sample(timings, "new_batch", writer, "graph_put_batch", batch=batch)
            selected = i % WIDTH
            approved = dict(edges[selected], status="Approved", confidence=92)
            sample(timings, "approve_one", writer, "graph_put_batch",
                   batch={"nodes": [], "edges": [approved]})
            sample(timings, "replay_batch", writer, "graph_put_batch", batch=batch)
            result = writer.call("graph_get_edge", source=source, predicate=PREDICATE,
                                 target=targets[selected])["edge"]
            require((result["status"], result["confidence"]) == expected, "replayed approval")
            adjacent = writer.call("graph_get_edge", source=source, predicate=PREDICATE,
                                   target=targets[(selected + 1) % WIDTH])["edge"]
            require((adjacent["status"], adjacent["confidence"]) == ("Extracted", 100), "ordinary edge")
    return {"timing": summarize(samples), "writer_peak_rss_mib": writer.peak_mib,
            "observed_replay": list(expected)}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--expect", choices=["candidate", "baseline"], required=True)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    print(json.dumps({"binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
                      "script_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
                      "platform": platform.platform(), "mode": "Buffer", "transport": "MCP stdio",
                      "samples": SAMPLES, "edges_per_batch": WIDTH,
                      **run_fixture(measure, binary, args.expect == "candidate")}, indent=2))
