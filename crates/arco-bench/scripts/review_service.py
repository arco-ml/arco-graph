#!/usr/bin/env python3
"""Exercise R05 and R04 via persistent MCP stdio on disposable synthetic Fjall vaults.

python3 crates/arco-bench/scripts/review_service.py /path/to/arco-graphd --expect candidate
Use --expect baseline with the archived pre-change binary, and identical sample counts.
stdout is JSON. On POSIX, the reported peak RSS is specific to each server process.
"""
import argparse
import collections
from datetime import datetime, timezone
import hashlib
import json
import math
import os
import platform
from pathlib import Path
import subprocess
import sys
import tempfile
import time


class Server:
    def __init__(self, binary, config, session="writer"):
        self.proc = subprocess.Popen(
            [binary, "stdio", config, session], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            text=True, encoding="utf-8", bufsize=1,
        )
        self.seq = 0

    def send(self, message):
        self.proc.stdin.write(json.dumps({"jsonrpc": "2.0", **message}, separators=(",", ":")) + "\n")
        self.proc.stdin.flush()

    def request(self, method, params):
        self.seq += 1
        self.send({"id": self.seq, "method": method, "params": params})
        line = self.proc.stdout.readline()
        if not line:
            raise RuntimeError(f"server closed its output during {method}")
        response = json.loads(line)
        if response.get("id") != self.seq or "error" in response:
            raise RuntimeError(response)
        return response["result"]

    def call(self, method, **params):
        result = self.request("tools/call", {"name": method, "arguments": {"vault": "v", **params}})
        value = result["content"][0]["text"]
        if result.get("isError"):
            raise RuntimeError(f"{method}: {value}")
        return json.loads(value)

    def __enter__(self):
        try:
            self.request("initialize", {"protocolVersion": "2025-11-25"})
            self.send({"method": "notifications/initialized"})
        except Exception:
            self.__exit__(*sys.exc_info())
            raise
        return self

    def __exit__(self, *exc):
        self.proc.stdin.close()
        self.proc.stdout.close()
        if hasattr(os, "wait4"):
            _, status, usage = os.wait4(self.proc.pid, 0)
            self.proc.returncode = os.waitstatus_to_exitcode(status)
            divisor = 1024 ** 2 if sys.platform == "darwin" else 1024
            self.peak_mib = round(usage.ru_maxrss / divisor, 2)
        else:
            self.proc.wait()
            self.peak_mib = None
        if self.proc.returncode and exc[0] is None:
            raise RuntimeError(f"server exited with {self.proc.returncode}")


def configuration(directory):
    config = Path(directory) / "config.json"
    config.write_text(json.dumps({
        "vaults": {"v": {"path": "vault", "create": True, "durability": "buffer"}},
        "sessions": {
            "writer": {"vaults": {"v": {"manage": True, "write": True,
                        "context": {"max_ring": "Secret", "allowed_scopes": [2]}}}},
            "reader": {"vaults": {"v": {}}},
        },
    }))
    return config


def sample(samples, metric, server, method, **params):
    start = time.perf_counter_ns()
    result = server.call(method, **params)
    samples[metric].append((time.perf_counter_ns() - start) / 1e6)
    return result


def summarize(samples):
    summary = {}
    for key, values in sorted(samples.items()):
        ordered = sorted(values)
        summary[key] = {"n": len(values)}
        for p in (50, 95, 99):
            rank = math.ceil(len(values) * p / 100) - 1
            summary[key][f"p{p}_ms"] = round(ordered[rank], 4)
    return summary


def require(condition, label):
    if not condition:
        raise ValueError(f"logic check failed: {label}")


def node(kind, label, **extra):
    return {"kind": kind, "original": list(label.encode()), "access_ring": "Public",
            "scope_id": 0, **extra}


def r05(binary, config, repeats, candidate):
    samples = collections.defaultdict(list)
    with Server(binary, config) as writer:
        anchor = writer.call("graph_put_batch", batch={
            "nodes": [node("problem", "anchor")], "edges": []})["nodes"][0]
    with Server(binary, config, "reader") as reader:
        absent = reader.call("graph_orthogonal_guard", uid=anchor)
        require(absent == [], "guard before trials")
    with Server(binary, config) as writer:
        fork = sample(samples, "fork_first", writer, "branch_control", action="fork",
                      name="trial", branch=0, premise="controlled premise", anchor_uid=anchor,
                      policy={"ring": "Secret", "scopes": [2]})
        branch = fork["branch_id"]
        require(fork["anchor_uid"] == (anchor if candidate else None), "fork anchor")
        for i in range(repeats):
            write = sample(samples, "batch_metadata", writer, "graph_put_batch", branch=branch, batch={
                "nodes": [node("hypothesis", str(i), status="Inferred", horizon=9)],
                "edges": [{"source": {"Existing": anchor}, "predicate": "supports",
                           "target": {"New": 0}, "status": "Inferred", "confidence": 81,
                           "weight_cost": 2.5, "attrs_json": list(b'{"source":"test"}')}],
            })
        hypothesis = write["nodes"][0]
        revision = write["revision"]
        for pattern in [{"Status": "Inferred"}, {"Horizon": 9}]:
            uids = writer.call("graph_pattern_intersect", branch=branch, pattern=pattern)["uids"]
            require((hypothesis in uids) == candidate, "status or horizon round-trip")
        with_status = writer.call("graph_pattern_intersect", branch=branch, pattern={"Status": "Extracted"})["uids"]
        at_zero = writer.call("graph_pattern_intersect", branch=branch, pattern={"Horizon": 0})["uids"]
        require((hypothesis in with_status) != candidate and (hypothesis in at_zero) != candidate,
                "writes must agree with the baseline or candidate contract")
        if candidate:
            meta = writer.call("graph_get_edge", branch=branch, source=anchor,
                               predicate="supports", target=hypothesis)["edge"]
            require((meta["status"], meta["confidence"], meta["weight_cost"])
                    == ("Inferred", 81, 2.5), "edge metadata")
            require(json.loads(bytes(meta["attrs_json"])) == {"source": "test"}, "edge attrs")
            motif = writer.call("graph_index_motif", branch=branch,
                                vertices=[anchor, hypothesis], predicates=["supports"])["hash"]
            roots = writer.call("graph_pattern_intersect", branch=branch,
                                pattern={"Motif": motif})["uids"]
            require(anchor in roots, "motif is queryable")
            for i in range(repeats):
                status, horizon = ("Approved", 10) if i % 2 == 0 else ("Inferred", 9)
                args = {"branch": branch, "uid": hypothesis, "status": status, "horizon": horizon}
                changed = sample(samples, "update_effective", writer, "graph_update_node", **args)
                same = sample(samples, "update_idempotent", writer, "graph_update_node", **args)
                require(changed["revision"] == same["revision"], "idempotent update revision")
                snapshot = writer.call("graph_get_node", branch=branch, uid=hypothesis,
                                       revision=changed["revision"])["node"]
                require((snapshot["status"], snapshot["horizon"]) == (status, horizon), "updated metadata")
            old = writer.call("graph_get_node", branch=branch, uid=hypothesis, revision=revision)["node"]
            require((old["status"], old["horizon"]) == ("Inferred", 9), "original metadata at past revision")
        writer.call("branch_control", branch=branch, action="discard", outcome="tested and rejected")
    with Server(binary, config) as writer:
        historic = writer.call("graph_orthogonal_guard", uid=anchor, branch=branch, revision=revision)
        require(len(historic) == int(candidate), "historical guard result count")
        if candidate:
            require(historic[0]["state"] == "Active" and not historic[0]["outcome"],
                    "historical guard must hide future outcome")
        for _ in range(repeats):
            hints = sample(samples, "guard_reopened", writer, "graph_orthogonal_guard", uid=anchor)
            require(len(hints) == int(candidate), "guard count after restart")
            if candidate:
                require((hints[0]["state"], hints[0]["premise"], hints[0]["outcome"])
                        == ("Discarded", "controlled premise", "tested and rejected"),
                        "discarded trial after restart")
    with Server(binary, config, "reader") as reader:
        require(reader.call("graph_orthogonal_guard", uid=anchor) == absent, "guard ACL equivalence")
    guard_peak = writer.peak_mib
    with Server(binary, config) as writer:
        writer.call("vault_mount")
        for i in range(repeats):
            trial = sample(samples, "fork", writer, "branch_control", action="fork",
                           name=f"cost-{i}", branch=0, premise="controlled premise", anchor_uid=anchor,
                           policy={"ring": "Secret", "scopes": [2]})
            sample(samples, "discard", writer, "branch_control", branch=trial["branch_id"],
                   action="discard", outcome="controlled outcome")
    return {"timings": summarize(samples), "reader_process_peak_mib": guard_peak,
            "checks": ["write metadata", "fork anchor", "guard active at past rev",
                       "guard discarded after restart", "guard ACL equivalence"],
            "stored_status": "Extracted" if hypothesis in with_status else "Inferred",
            "stored_horizon": 0 if hypothesis in at_zero else 9,
            "anchor_uid": fork["anchor_uid"], "guard_rows": len(hints)}


def document(key, group, steps, predicate="feeds", retain=True):
    claims = []
    segments = []
    for i in range(steps):
        source, target = f"{group}-{i}", f"{group}-{i + 1}"
        segments.append({"text": f"{source} {predicate} {target}",
                         "location": {"Lines": {"first": i + 1, "last": i + 1}}})
        if retain:
            claims.append({"subject": {"kind": "unit", "name": source},
                           "predicate": predicate, "object": {"kind": "unit", "name": target},
                           "segment": i})
    original = "\n".join(x["text"] for x in segments) if retain else "removed"
    return {"key": key, "title": key, "original": list(original.encode()), "ring": "Public",
            "scope": 0, "segments": segments if retain else [], "claims": claims}


def r04_logic(binary, config, candidate):
    sources = [document(k, "pump", 1) for k in ("one", "two")]
    with Server(binary, config) as writer:
        for doc in sources:
            rev = writer.call("corpus_import", document=doc)["revision"]
        rows = writer.call("corpus_relations", limit=20)["relations"]
        require(len(rows) == 1 and len(rows[0]["sources"]) == 2, "two citations one relation")
        uid, target = rows[0]["subject_uid"], rows[0]["object_uid"]
        hop = {"uid": uid, "predicate": "feeds", "direction": "Forward", "hops": 1}
        fork = writer.call("branch_control", branch=0, action="fork", name="audit",
                           premise="pinned view")["branch_id"]
        private = writer.call("branch_control", branch=0, action="fork", name="hidden",
                              premise="closed context", policy={"ring": "Secret", "scopes": [2]})["branch_id"]
        secret = document("secret", "private", 1)
        secret.update(ring="Secret", scope=2)
        writer.call("corpus_import", branch=private, document=secret)
        for key, remaining in [("one", 1), ("two", 0)]:
            writer.call("corpus_import", document=document(key, "pump", 1, retain=False))
            rows = writer.call("corpus_traverse", **hop)["relations"]
            require(len(rows) == int(remaining > 0) and
                    (not remaining or len(rows[0]["sources"]) == remaining), "source withdrawal")
            native = writer.call("graph_traverse", **hop)["uids"]
            require(native == ([target] if candidate and remaining else []), "native withdrawal")
    for session in ("writer", "reader"):
        with Server(binary, config, session) as api:
            for where in ({"revision": rev}, {"branch": fork}):
                restored = api.call("corpus_traverse", **hop, **where)["relations"]
                require(len(restored) == 1 and len(restored[0]["sources"]) == 2, "history or fork citations")
                require(api.call("graph_traverse", **hop, **where)["uids"]
                        == ([target] if candidate else []), "native historical view")
            require(api.call("corpus_relations")["relations"] == [], "private data absent in main")
            if session == "reader":
                try:
                    api.call("corpus_relations", branch=private)
                except RuntimeError as err:
                    require("not visible" in str(err) or "authorization" in str(err)
                            or "access" in str(err) or "unknown branch" in str(err), "expected ACL denial")
                else:
                    raise ValueError("private branch is readable")
    return ["two documents one relation", "withdraw one then both", "native traversal",
            "historical revision and fork after restart", "private branch isolation"]


def r04_scale(binary, config, count, repeats, candidate):
    timings = collections.defaultdict(list)
    with Server(binary, config) as loader:
        for i in range(count):
            predicate = "target_link" if i == 0 else "other_link"
            doc = document(f"doc-{i}", f"unit-{i}", 5, predicate)
            require(sample(timings, "corpus_import", loader, "corpus_import", document=doc)["written"],
                    "each document creates a revision")
            if i == 0:
                rows = loader.call("corpus_relations", limit=5)["relations"]
                first = next(r for r in rows if r["subject"]["name"] == "unit-0-0")
                uid = first["subject_uid"]
                expected = sorted(r["object_uid"] for r in rows if r["subject"]["name"] != "unit-0-4")
    with Server(binary, config) as reader:
        hop = {"uid": uid, "predicate": "target_link", "hops": 4, "direction": "Forward"}
        operations = [
            ("corpus_relations_subject", "corpus_relations", {"subject": uid}, "relations", 1),
            ("corpus_relations_first50", "corpus_relations", {"limit": 50}, "relations", min(50, count * 5)),
            ("corpus_traverse4", "corpus_traverse", hop, "relations", 4),
            ("graph_traverse4", "graph_traverse", hop, "uids", 4 if candidate else 0),
            ("graph_pattern", "graph_pattern_intersect", {"pattern": {"Predicate": "target_link"}},
             "uids", 5 if candidate else 0),
        ]
        for n in range(repeats + 1):
            for key, method, args, field, length in operations:
                result = sample(timings, key if n else f"first_{key}", reader, method, **args)[field]
                require(len(result) == length, f"{key} count")
                if key == "graph_traverse4" and candidate:
                    require(sorted(result) == expected, "native 4-hop endpoints")
    graph_peak = reader.peak_mib
    with Server(binary, config) as reader:
        # Keep the text index and graph-only high-water marks in separate processes.
        query = {"query": "unit-0-0", "limit": 50}
        for n in range(repeats + 1):
            prefix = "" if n else "first_"
            hits = sample(timings, prefix + "corpus_search", reader, "corpus_search", **query)["hits"]
            require(len(hits) == 1, "unique document passage")
            start = time.perf_counter_ns()
            if candidate:
                both = reader.call("corpus_search", include_native=True, **query)
                found = both["node_uids"]
            else:
                both = reader.call("corpus_search", **query)
                found = reader.call("graph_pattern_intersect", pattern={"Text": query["query"]})["uids"][:50]
            timings[prefix + "combined_text_search"].append((time.perf_counter_ns() - start) / 1e6)
            require(both["hits"] == hits and uid in found, "document and native search agree")
    return {"documents": count, "claims": count * 5, "timings": summarize(timings),
            "loader_process_peak_mib": loader.peak_mib, "graph_query_peak_mib": graph_peak,
            "text_query_peak_mib": reader.peak_mib}


def r04_upgrade(binary, config, legacy, count):
    """Both executables see the same synthetic vault. The upgrade must preserve its revisions."""
    with Server(legacy, config) as writer:
        for i in range(count):
            doc = document(f"doc-{i}", f"unit-{i}", 5)
            revision = writer.call("corpus_import", document=doc)["revision"]
            if i == 0:
                rows = writer.call("corpus_relations", limit=5)["relations"]
                first = next(r for r in rows if r["subject"]["name"] == "unit-0-0")
        fork = writer.call("branch_control", action="fork", branch=0, name="old", premise="before withdrawal")
        writer.call("corpus_import", document=document("doc-0", "unit-0", 5, retain=False))
    hop = {"uid": first["subject_uid"], "predicate": "feeds", "direction": "Forward", "hops": 1}
    timings = collections.defaultdict(list)
    peaks = {}
    for phase, exe in (("legacy_open", legacy), ("upgrade_open", binary), ("reopen", binary)):
        with Server(exe, config) as reader:
            sample(timings, phase, reader, "vault_mount")
            require(not reader.call("corpus_traverse", **hop)["relations"], "legacy withdrawal")
            for where in ({"revision": revision}, {"branch": fork["branch_id"]}):
                restored = reader.call("corpus_traverse", **hop, **where)["relations"]
                require(restored == [first], "original citation including branch and revision")
                native = reader.call("graph_traverse", **hop, **where)["uids"]
                require(native == ([] if phase == "legacy_open" else [first["object_uid"]]), "backfilled link")
        peaks[phase] = reader.peak_mib
    return {"documents": count, "timings": summarize(timings), "process_peak_mib": peaks}


def run_fixture(fn, binary, *args):
    with tempfile.TemporaryDirectory(prefix="arco-review-synthetic-") as temp:
        return fn(binary, configuration(temp), *args)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--expect", required=True, choices=["baseline", "candidate"])
    parser.add_argument("--legacy-binary", type=Path,
                        help="also open a synthetic pre-change vault at each R04 size")
    parser.add_argument("--block", default="all", choices=["all", "r04", "r05"])
    parser.add_argument("--sizes", nargs="+", type=int, default=[100, 1000, 5000])
    parser.add_argument("--samples", type=int, default=24)
    args = parser.parse_args()
    if args.samples < 1 or min(args.sizes) < 1:
        parser.error("samples and corpus sizes must be positive")
    binary = args.binary.resolve(strict=True)
    candidate = args.expect == "candidate"
    if args.legacy_binary and (not candidate or args.block == "r05"):
        parser.error("--legacy-binary requires a candidate run including R04")
    report = {"binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
              "harness_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
              "expect": args.expect, "platform": platform.platform(), "arch": platform.machine(),
              "sample_count": args.samples, "durability": "Buffer", "transport": "MCP stdio",
              "percentiles": "nearest rank", "memory": "per-process high-water RSS (MiB)",
              "started_utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
              "corpus_fixture": "5 claims in a chain per document; 4 hops from first subject"}
    if hasattr(os, "getloadavg"):
        report["loadavg_start"] = list(os.getloadavg())
    if args.block in ("all", "r05"):
        report["r05"] = run_fixture(r05, binary, args.samples, candidate)
    if args.block in ("all", "r04"):
        report["r04_checks"] = run_fixture(r04_logic, binary, candidate)
        report["r04"] = []
        for n in args.sizes:
            print(f"R04 {args.expect}: {n} documents", file=sys.stderr, flush=True)
            report["r04"].append(run_fixture(r04_scale, binary, n, args.samples, candidate))
        if args.legacy_binary:
            legacy = args.legacy_binary.resolve(strict=True)
            report["legacy_binary_sha256"] = hashlib.sha256(legacy.read_bytes()).hexdigest()
            report["r04_upgrade"] = []
            for n in args.sizes:
                print(f"R04 upgrade: {n} documents", file=sys.stderr, flush=True)
                report["r04_upgrade"].append(run_fixture(r04_upgrade, binary, legacy, n))
    if hasattr(os, "getloadavg"):
        report["loadavg_end"] = list(os.getloadavg())
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
