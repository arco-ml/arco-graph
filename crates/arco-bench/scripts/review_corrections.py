#!/usr/bin/env python3
"""Compare the R04/R05 review checkpoint and revised service on synthetic MCP fixtures."""
import argparse
from collections import defaultdict
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import platform

from review_service import Server, document, node, require, run_fixture, sample, summarize


def expect_error(message, server, method, **arguments):
    try:
        server.call(method, **arguments)
    except RuntimeError as error:
        require(message in str(error), f"{method}: unexpected error {error}")
        return str(error)
    raise ValueError(f"{method}: expected '{message}'")


def guards(binary, config, count, revised):
    timings = defaultdict(list)
    with Server(binary, config) as writer:
        anchor = writer.call("graph_put_batch", batch={
            "nodes": [node("problem", "anchor")], "edges": []})["nodes"][0]
        trial = writer.call("branch_control", action="fork", branch=0, anchor_uid=anchor,
                            name="maintenance", premise="inspection",
                            policy={"ring": "Secret", "scopes": [2]})
        write = writer.call("graph_put_batch", branch=trial["branch_id"], batch={
            "nodes": [node("hypothesis", "trial", status="Inferred", horizon=9)], "edges": []})
        writer.call("branch_control", action="discard", branch=trial["branch_id"], outcome="rejected")
    args = {"uid": anchor, "branch": 0}
    history = {**args, "revision": write["revision"]}
    discarded = [{"name": "maintenance", "premise": "inspection", "state": "Discarded", "outcome": "rejected"}]
    active = [{**discarded[0], "state": "Active", "outcome": ""}]
    method = "graph_orthogonal_guard"
    with Server(binary, config) as writer:
        require(writer.call(method, **args) == discarded, "current guard after restart")
        if revised:
            require(writer.call(method, **history) == active, "historical guard on idle main")
        else:
            expect_error("revision outside branch history", writer, method, **history)
        for _ in range(count):
            require(sample(timings, "current_guard", writer, method, **args) == discarded, "current guard")
        if revised:
            for _ in range(count):
                require(sample(timings, "historical_guard_main", writer, method, **history) == active,
                        "historical guard")
    with Server(binary, config, "reader") as reader:
        require(reader.call(method, **args) == [], "hidden trial")
        expect_error("revision outside branch history", reader, method, **history)
    return {"timings": summarize(timings), "query_peak_mib": writer.peak_mib,
            "unavailable": {} if revised else {"historical_guard_main": "revision outside branch history"}}


def secret_version(version):
    doc = document("inspection", "plant", 1)
    doc.update(ring="Secret", scope=2, original=list(f"inspection edition {version}".encode()))
    doc["segments"][0]["location"] = {"Page": version + 1}
    return doc


def citation(key, branch, write, location):
    return {"key": key, "branch": branch, "revision": write["revision"],
            "document": write["document"], "location": location}


def check_sources(edge, expected):
    by_key = lambda row: row["key"]
    require(edge["edge"] is None and sorted(edge["sources"], key=by_key) == sorted(expected, key=by_key),
            "exact edge must return the expected current source UIDs, locations and revisions")


def document_claims(binary, config, count, revised, with_refs):
    timings = defaultdict(list)
    with Server(binary, config) as writer:
        public = document("drawing", "plant", 1)
        first = writer.call("corpus_import", document=public)
        require(first["written"] and first["claims"] == 1, "public document")
        visible = citation("drawing", 0, first, public["segments"][0]["location"])
        row, = writer.call("corpus_relations")["relations"]
        edge = {"source": row["subject_uid"], "predicate": "feeds", "target": row["object_uid"]}
        check_sources(writer.call("graph_get_edge", **edge), [visible])
        branch = writer.call("branch_control", branch=0, action="fork", name="restricted", premise="inspection",
                             policy={"ring": "Secret", "scopes": [2]})["branch_id"]
        args = {"branch": branch}
        if with_refs:
            args["entity_refs"] = [{"entity": row["subject"], "uid": edge["source"]},
                                   {"entity": row["object"], "uid": edge["target"]}]
            if not revised:
                expect_error("unknown field `entity_refs`", writer, "corpus_import", document=secret_version(0), **args)
                return {"timings": {}, "unavailable": "checkpoint rejects entity_refs; no linked write or read timed"}
        previous = writer.call("corpus_import", document=secret_version(0), **args)
        require(previous["written"] and previous["claims"] == 1, "initial private document")
        private_edge = dict(edge)
        if not with_refs:
            rows = writer.call("corpus_relations", branch=branch)["relations"]
            (private,) = [row for row in rows if any(s["key"] == "inspection" for s in row["sources"])]
            private_edge.update(source=private["subject_uid"], target=private["object_uid"])
            require(private_edge["source"] != edge["source"] and private_edge["target"] != edge["target"],
                    "unconfirmed names have separate endpoint UIDs")
        for version in range(1, count + 1):
            doc = secret_version(version)
            write = sample(timings, "replace_document", writer, "corpus_import", document=doc, **args)
            require(write["written"] and write["claims"] == 1 and write["revision"] > previous["revision"],
                    "every timed replacement must commit")
            private_source = citation("inspection", branch, write, doc["segments"][0]["location"])
            sources = [visible, private_source] if with_refs else [private_source]
            check_sources(writer.call("graph_get_edge", branch=branch, **private_edge), sources)
            previous = write
    with Server(binary, config) as authorized:
        expected = [visible, private_source] if with_refs else [visible]
        check_sources(authorized.call("graph_get_edge", branch=branch, **edge), expected)
        for _ in range(count):
            check_sources(sample(timings, "read_public_edge_authorized_on_fork", authorized,
                                 "graph_get_edge", branch=branch, **edge), expected)
    with Server(binary, config, "reader") as reader:
        expect_error("unknown branch", reader, "graph_get_edge", branch=branch, **edge)
        check_sources(reader.call("graph_get_edge", **edge), [visible])
        for _ in range(count):
            check_sources(sample(timings, "read_public_edge_restricted_on_main", reader,
                                 "graph_get_edge", **edge), [visible])
    return {"timings": summarize(timings), "source_count_on_public_edge": {"fork": len(expected), "main": 1},
            "write_peak_mib": writer.peak_mib, "authorized_read_peak_mib": authorized.peak_mib,
            "restricted_read_peak_mib": reader.peak_mib}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--expect", required=True, choices=["checkpoint", "revised"])
    parser.add_argument("--samples", type=int, default=200)
    args = parser.parse_args()
    if args.samples < 1:
        parser.error("--samples must be positive")
    binary = args.binary.resolve(strict=True)
    revised = args.expect == "revised"
    hashes = {path.name: hashlib.sha256(path.read_bytes()).hexdigest() for path in
              (binary, Path(__file__), Path(__file__).with_name("review_service.py"))}
    report = {"build": args.expect, "sha256": hashes, "samples_per_metric": args.samples,
              "profile": "MCP stdio, one client, Buffer, fresh synthetic Fjall vault per scenario",
              "write_workload": "one actual replacement per sample, same key, new content and citation page",
              "timing": "wall clock milliseconds per RPC, nearest-rank percentiles",
              "rss": "dedicated process high-water mark, MiB",
              "started_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
              "platform": platform.platform()}
    report["r05"] = run_fixture(guards, binary, args.samples, revised)
    for name, refs in (("r04_without_refs", False), ("r04_with_refs", True)):
        report[name] = run_fixture(document_claims, binary, args.samples, revised, refs)
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
