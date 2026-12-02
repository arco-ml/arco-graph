#!/usr/bin/env python3
"""Measure writes and exact reverse reads as equally sized fan-outs touch more pages."""
import argparse
from collections import defaultdict
import hashlib
import json
from pathlib import Path
import random

from fanout_queries import create_nodes, edge, traverse
from review_service import Server, require, run_fixture, sample, summarize

PAGE = 1024
PAGES = (1, 16, 128, 512)
WIDTH = 512
SOURCES = 128
SEED = 0xA4C00001


def targets_for(source, pages):
    rng = random.Random(SEED + source)
    return [page * PAGE + offset for page in range(1, pages + 1)
            for offset in sorted(rng.sample(range(PAGE), WIDTH // pages))]


def measure(binary, config):
    last_uid = (max(PAGES) + 1) * PAGE - 1
    with Server(binary, config) as writer:
        for first in range(1, last_uid + 1, 4096):
            count = min(4096, last_uid - first + 1)
            allocated = create_nodes(writer, count, "part")
            require(allocated[0] == first and allocated[-1] == first + count - 1,
                    "contiguous synthetic node allocation")

    report = {}
    for pages in PAGES:
        predicate = f"feeds-{pages}"
        incoming = defaultdict(list)
        probes = []
        timings = defaultdict(list)
        with Server(binary, config) as writer:
            for source in range(1, SOURCES + 1):
                targets = targets_for(source, pages)
                probes.append(targets[(source * 17) % WIDTH])
                for target in targets:
                    incoming[target].append(source)
                batch = {"nodes": [], "edges": [edge(source, t, predicate) for t in targets]}
                sample(timings, "write", writer, "graph_put_batch", batch=batch)
        with Server(binary, config, "reader") as reader:
            for source, target in enumerate(probes, 1):
                traverse(reader, timings, "reverse_hit", target, predicate, "Reverse", incoming[target])
                neighbor = target ^ 1
                traverse(reader, timings, "reverse_adjacent", neighbor, predicate, "Reverse",
                         incoming[neighbor])
                traverse(reader, None, "forward", source, predicate, "Forward", targets_for(source, pages))
        report[pages] = {"timing": summarize(timings), "writer_rss_mib": writer.peak_mib,
                         "reader_rss_mib": reader.peak_mib}
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path, help="release arco-graphd executable")
    binary = parser.parse_args().binary.resolve(strict=True)
    print(json.dumps({"binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
                      "harness_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
                      "mode": "Buffer", "transport": "MCP stdio", "page_size": PAGE,
                      "sources": SOURCES, "targets_per_source": WIDTH, "seed": SEED,
                      "by_page_count": run_fixture(measure, binary)}, indent=2))
