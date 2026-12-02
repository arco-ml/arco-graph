#!/usr/bin/env python3
"""Measure and verify fan-out reads through MCP stdio on disposable Buffer vaults.

Run once per binary. For an ABBA comparison, use the baseline binary first and
last and the candidate twice in between, keeping a separate JSON file per run.
"""
import argparse
from collections import defaultdict
import hashlib
import json
from pathlib import Path

from review_service import Server, node, require, run_fixture, sample, summarize


def create_nodes(writer, count, kind):
    return writer.call("graph_put_batch", batch={
        "nodes": [node(kind, kind) for _ in range(count)], "edges": [],
    })["nodes"]


def edge(source, target, predicate):
    return {"source": {"Existing": source}, "predicate": predicate, "target": {"Existing": target}}


def put_fanout(writer, source, targets):
    writer.call("graph_put_batch", batch={
        "nodes": [], "edges": [edge(source, target, "feeds") for target in targets],
    })


def query(reader, samples, metric, method, **params):
    if samples is None:
        return reader.call(method, **params)
    return sample(samples, metric, reader, method, **params)


def traverse(reader, samples, metric, uid, predicate, direction, expected):
    reply = query(reader, samples, metric, "graph_traverse",
                  uid=uid, predicate=predicate, hops=1, direction=direction)
    require(reply["uids"] == expected, f"{metric}: exact ordered UIDs")


def point(reader, samples, metric, source, predicate, target, present):
    reply = query(reader, samples, metric, "graph_get_edge",
                  source=source, predicate=predicate, target=target)
    props = reply["edge"]
    require((props is not None) == present, f"{metric}: edge presence")
    if present:
        require((props["status"], props["confidence"], props["weight_cost"])
                == ("Extracted", 100, 0), f"{metric}: default properties")
        require(not reply.get("sources"), f"{metric}: source count")


def dense(binary, config):
    with Server(binary, config) as writer:
        sources = create_nodes(writer, 128, "source")
        targets = create_nodes(writer, 1024, "target")
    results = {}
    for start, count in [(0, 32), (32, 128)]:
        with Server(binary, config) as writer:
            for source in sources[start:count]:
                put_fanout(writer, source, targets)
        neighbors = sources[:count]
        timings = defaultdict(list)
        with Server(binary, config, "reader") as reader:
            for round_id in range(-1, 64):
                samples = timings if round_id >= 0 else None
                index = max(round_id, 0)
                target = targets[(17 * index) % len(targets)]
                source = sources[index % count]
                traverse(reader, samples, "reverse", target, "feeds", "Reverse", neighbors)
                traverse(reader, samples, "forward", source, "feeds", "Forward", targets)
                point(reader, samples, "point", source, "feeds", target, True)
        results[count] = {"timing": summarize(timings), "reader_rss_mib": reader.peak_mib}
    return results


def sparse(binary, config):
    with Server(binary, config) as writer:
        sources = create_nodes(writer, 128, "source")
        targets = create_nodes(writer, 2304, "target")
        for i, source in enumerate(sources):
            start = 16 if i < 2 else 160
            put_fanout(writer, source, targets[start:start + 256])
        writer.call("graph_put_batch", batch={
            "nodes": [], "edges": [
                edge(source, targets[2000 + i % 64], "ordinary")
                for i, source in enumerate(sources)
            ],
        })
    timings = defaultdict(list)
    with Server(binary, config, "reader") as reader:
        for round_id in range(-2, 128):
            samples = timings if round_id >= 0 else None
            index = (19 * max(round_id, 0)) % 64
            target = targets[20 + index]
            ordinary_target = targets[2000 + index]
            ordinary_probe = targets[2050 + index % 8]
            traverse(reader, samples, "sparse_128", target, "feeds", "Reverse", sources[:2])
            traverse(reader, samples, "empty_128", targets[512 + index], "feeds", "Reverse", [])
            traverse(reader, samples, "empty_page", targets[2100 + index], "feeds", "Reverse", [])
            traverse(reader, samples, "ordinary", ordinary_target, "ordinary", "Reverse",
                     [sources[index], sources[index + 64]])
            point(reader, samples, "point_sparse_hit", sources[index % 2], "feeds", target, True)
            point(reader, samples, "point_sparse_miss", sources[2 + index], "feeds", target, False)
            point(reader, samples, "point_ordinary_hit", sources[index + 64], "ordinary",
                  ordinary_target, True)
            point(reader, samples, "point_ordinary_miss", sources[index + 64], "ordinary",
                  ordinary_probe, ordinary_probe == ordinary_target)
    return {"timing": summarize(timings), "reader_rss_mib": reader.peak_mib}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path, help="release arco-graphd executable")
    binary = parser.parse_args().binary.resolve(strict=True)
    print(json.dumps({
        "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
        "harness_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        "durability": "Buffer", "transport": "MCP stdio", "percentiles": "nearest rank",
        "dense": run_fixture(dense, binary), "sparse": run_fixture(sparse, binary),
    }, indent=2))


if __name__ == "__main__":
    main()
