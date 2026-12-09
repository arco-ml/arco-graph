#!/usr/bin/env python3
"""Measure the complete offline question-to-citation flow against a frozen bilingual fixture.

python3 r08_knowledge_path.py ARCO_GRAPHD --encoder ARCO_E5 --model LOCAL_E5_DIR
The encoder is the arco-e5 plugin, connected as an external tool (docs/connettore.md).
The fixture runs in a temporary Fjall vault. stdout is JSON; a failed judgment exits nonzero.
"""
import argparse
from collections import defaultdict
from contextlib import contextmanager
import hashlib
from http.client import HTTPConnection
import json
import os
from pathlib import Path
import secrets
import subprocess
import sys
import tempfile
from time import perf_counter_ns

from review_service import configuration, require, summarize


FIXTURE = Path(__file__).resolve().parents[1] / "fixtures/r08-knowledge-path/cases.json"
LOCATION = {"Lines": {"first": 1, "last": 1}}


class RpcError(RuntimeError):
    pass


@contextmanager
def serve(binary, config, tokens):
    env = {**os.environ, "HF_HUB_OFFLINE": "1", "TRANSFORMERS_OFFLINE": "1",
           "OMP_NUM_THREADS": "4", "OPENBLAS_NUM_THREADS": "1",
           "VECLIB_MAXIMUM_THREADS": "1", "TOKENIZERS_PARALLELISM": "false"}
    proc = subprocess.Popen([binary, "http", config, "127.0.0.1:0"],
                            stderr=subprocess.PIPE, text=True, env=env)
    try:
        address = proc.stderr.readline().strip()
        require(address.startswith("Arco Graph JSON-RPC listening on 127.0.0.1:"),
                f"loopback server startup ({address})")
        port = int(address.rsplit(":", 1)[1])

        def call(who, method, **params):
            http = HTTPConnection("127.0.0.1", port, timeout=180)
            try:
                http.request("POST", "/rpc", json.dumps({
                    "jsonrpc": "2.0", "id": 1, "method": method, "params": {"vault": "v", **params}
                }), {"Authorization": f"Bearer {tokens[who]}", "Content-Type": "application/json"})
                response = http.getresponse()
                require(response.status == 200, f"HTTP {method}: {response.status}")
                data = json.loads(response.read())
                if "error" in data:
                    raise RpcError(f"{method}: {data['error']}")
                return data["result"]
            finally:
                http.close()

        try:
            yield call, proc.pid
        finally:
            call("writer", "vault_unmount")
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()
        proc.stderr.close()


def rss_sample(pid, phase):
    """Take a single process-table snapshot outside request timing. ps reports KiB."""
    if os.name != "posix":
        return None
    table = subprocess.check_output(["ps", "-ax", "-o", "pid=,ppid=,rss="], text=True)
    rows = [tuple(map(int, row.split())) for row in table.splitlines()]
    server, = (rss for p, _, rss in rows if p == pid)
    workers = [rss for _, parent, rss in rows if parent == pid]
    require(len(workers) == 1, "one direct encoder process per tested vault")
    return {"phase": phase, "server_kib": server, "encoder_kib": workers[0],
            "sum_kib": server + workers[0]}


def file_hash(path):
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def entity(kind, name):
    return {"kind": kind, "name": name}


def claim(subject, predicate, target):
    return {"subject": subject, "predicate": predicate, "object": target, "segment": 0}


def put(call, key, text, edges=(), branch=0, refs=()):
    doc = {"key": key, "title": key, "original": list(text.encode()), "segments": [
        {"text": text, "location": LOCATION}], "claims": list(edges),
           "ring": "Secret" if branch else "Public", "scope": 2 if branch else 0}
    write = call("writer", "corpus_import", document=doc, branch=branch, entity_refs=list(refs))
    require(write["written"] and write["claims"] == len(edges), f"ingest {key}")
    return {"document": write["document"], "key": key, "branch": branch,
            "revision": write["revision"], "location": LOCATION, "excerpt": text}


def read(call, question, who="reader", **view):
    start = perf_counter_ns()
    result = call(who, "corpus_knowledge_path", limit=1, query=question, **view)
    elapsed = (perf_counter_ns() - start) / 1e6
    require(len(result["hits"]) == 1, "one top-ranked passage")
    return result, elapsed


def has_source(edge, expected):
    return any(all(src.get(k) == v for k, v in expected.items()) for src in edge["sources"])


def has_path(response, case, docs):
    hit, = response["hits"]
    if hit["key"] != case["anchor"] or hit["document"] != docs[case["anchor"]]["document"]:
        return False
    for path in hit["paths"]:
        anchor, next_edge = path["anchor"], path["next"]
        if next_edge and (
            anchor["subject"] == entity("problem", case["problem"])
            and anchor["predicate"] == "assigned_to"
            and anchor["object"] == next_edge["subject"] == entity("finding", case["finding"])
            and anchor["object_uid"] == path["via_uid"] == next_edge["subject_uid"]
            and next_edge["predicate"] == "adopted"
            and next_edge["object"] == entity("decision", case["decision"])
            and has_source(anchor, docs[case["anchor"]]) and has_source(next_edge, docs[case["record"]])
            and any(s["segment"] == hit["segment"] for s in anchor["sources"])
        ):
            return True
    return False


def check_original(call, who, source):
    blob = call(who, "get_raw_blob", uid=source["document"], branch=source["branch"],
                revision=source["revision"])
    require(bytes(blob["bytes"]).decode() == source["excerpt"], f"original {source['key']}")


def run(binary, config, tokens, fixture):
    cases = fixture["cases"]
    cold, control, secret = cases[0], fixture["control"], fixture["private"]
    question = cold["questions"][0]
    docs, answers, metrics, rows, rss = {}, {}, defaultdict(list), [], []
    with serve(binary, config, tokens) as (call, pid):
        for case in cases:
            finding = entity("finding", case["finding"])
            anchor = claim(entity("problem", case["problem"]), "assigned_to", finding)
            decision = claim(finding, "adopted", entity("decision", case["decision"]))
            docs[case["anchor"]] = put(call, case["anchor"], case["passage"], [anchor])
            docs[case["record"]] = put(call, case["record"], case["evidence"], [decision])
        docs[control["key"]] = put(call, control["key"], control["passage"])
        for src in docs.values():
            check_original(call, "reader", src)

        for case in cases:
            for q in case["questions"]:
                response, elapsed = read(call, q)
                if not rows:
                    metrics["first_request_fresh_process"].append(elapsed)
                    rss.append(rss_sample(pid, "after_first_query"))
                hit, = response["hits"]
                answers[q] = response
                rows.append({"query": q, "expected": case["anchor"], "retrieved": hit["key"],
                             "expected_decision": case["decision"], "score": hit["score"],
                             "retrieved_decisions": [p["next"]["object"]["name"]
                                                     for p in hit["paths"] if p["next"]],
                             "correct_cited_path": len(hit["paths"]) == 1 and has_path(response, case, docs)})
        for _ in range(fixture["warm_repetitions"]):
            for q, original in answers.items():
                result, elapsed = read(call, q)
                require(result == original, "stable warm response")
                metrics["warm_query"].append(elapsed)
        rss.append(rss_sample(pid, "after_warm_queries"))
        negative, _ = read(call, control["query"])
        hit, = negative["hits"]
        before = answers[question]
        report = {"positive_queries": rows,
                  "top1_correct": sum(r["retrieved"] == r["expected"] for r in rows),
                  "correct_cited_paths": sum(r["correct_cited_path"] for r in rows),
                  "control": {"retrieved": hit["key"], "paths": len(hit["paths"]),
                              "correct": hit["key"] == control["key"] and
                              len(hit["paths"]) == control["expected_paths_from_this_passage"]},
                  "public_example": {"query": question, "response": before}}
        if not has_path(before, cold, docs):
            return {**report, "checks": ["skipped fork and withdrawal: initial decision missing"],
                    "timings": summarize(metrics), "samples_ms": dict(metrics)}
        old_rev = before["revision"]
        branch = call("writer", "branch_control", action="fork", branch=0, name="staff",
                      premise="confidential annex", policy={"ring": "Secret", "scopes": [2]})["branch_id"]
        anchor = next(p["anchor"] for p in before["hits"][0]["paths"] if p["next"])
        finding = entity("finding", secret["finding"])
        secret_edge = claim(finding, "adopted", entity("decision", secret["decision"]))
        docs[secret["key"]] = put(call, secret["key"], secret["evidence"], [secret_edge], branch,
                                  [{"entity": finding, "uid": anchor["object_uid"]}])
        private_case = {**cold, "record": secret["key"], "decision": secret["decision"]}

        def private_check(client):
            result, elapsed = read(client, question, "writer", branch=branch)
            require(has_path(result, private_case, docs), "authorized annex in fork")
            require(has_path(result, cold, docs), "fork retains inherited decision")
            check_original(client, "writer", docs[secret["key"]])
            return elapsed

        metrics["private_view_first_request"].append(private_check(call))
        rss.append(rss_sample(pid, "after_private_view"))
        after, _ = read(call, question)
        require(after == before, "identical public response after private warmup")
        try:
            read(call, question, branch=branch)
        except RpcError as error:
            require("branch" in str(error).lower(), "hidden branch read denied")
        else:
            raise ValueError("reader opened the private branch")
        hidden = call("reader", "get_raw_blob", uid=docs[secret["key"]]["document"])
        require(hidden["bytes"] is None, "private source inaccessible on public branch")

        replacement = put(call, cold["record"], "These minutes have been withdrawn.")
        require(replacement["document"] != docs[cold["record"]]["document"], "replacement source UID")
        current, elapsed = read(call, question)
        metrics["public_after_replacement"].append(elapsed)
        hit, = current["hits"]
        require(hit["key"] == cold["anchor"] and
                all(p["next"] is None for p in hit["paths"]) and bool(hit["paths"]),
                "only supported anchor remains after withdrawing the decision")
        old, _ = read(call, question, revision=old_rev)
        require(old == before, "historical answer unchanged after withdrawal")

    with serve(binary, config, tokens) as (reopened, pid):
        current_again, elapsed = read(reopened, question)
        metrics["fresh_process_existing_vault"].append(elapsed)
        require(current_again == current, "current answer after reopen")
        metrics["private_view_after_reopen"].append(private_check(reopened))
        old_again, _ = read(reopened, question, revision=old_rev)
        require(old_again == before, "historical public answer after privileged warmup and reopen")
        rss.append(rss_sample(pid, "after_reopen_and_history"))
        for key in (cold["anchor"], cold["record"]):
            check_original(reopened, "reader", docs[key])

    return {**report,
            "withdrawal": {"decision_source": docs[cold["record"]], "replacement_source": replacement,
                           "before_revision": old_rev, "after_revision": current["revision"]},
            "checks": ["independent cited documents", "original bytes", "two readers, one server",
                       "secret fork", "unchanged public result after privileged warmup",
                       "historical view after replacement", "repeat after clean reopen"],
            "timings": summarize(metrics), "samples_ms": dict(metrics),
            "rss_samples": [r for r in rss if r],
            "rss_note": "POSIX process-table samples after requests. Summed RSS can count shared pages twice."}


def semantic_configuration(directory, binary, encoder, model):
    cfg = configuration(directory)
    data = json.loads(cfg.read_text())
    data["connectors"] = {"e5": {"command": str(encoder.resolve()), "args": ["--model", str(model.resolve())]}}
    data["vaults"]["v"]["semantic"] = {"connector": "e5"}
    tokens = {session: secrets.token_urlsafe(32) for session in data["sessions"]}
    for name, token in tokens.items():
        data["sessions"][name]["token_hash"] = subprocess.check_output(
            [binary, "hash-token"], input=token, text=True).strip()
    cfg.write_text(json.dumps(data))
    return cfg, tokens


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--encoder", type=Path, required=True)
    parser.add_argument("--model", type=Path, required=True)
    args = parser.parse_args()
    fixture_bytes = FIXTURE.read_text(encoding="utf-8").encode("utf-8")  # Canonical LF on Windows.
    fixture = json.loads(fixture_bytes)
    require(fixture["retrieval_k"] == 1, "frozen top-1 protocol")
    with tempfile.TemporaryDirectory(prefix="arco-path-") as directory:
        cfg, tokens = semantic_configuration(directory, args.binary, args.encoder, args.model)
        report = run(args.binary, cfg, tokens, fixture)
    report["fixture_sha256"] = hashlib.sha256(fixture_bytes).hexdigest()
    report["server_sha256"] = file_hash(args.binary)
    report["encoder_sha256"] = file_hash(args.encoder)
    report["model_files_sha256"] = {p.relative_to(args.model).as_posix(): file_hash(p)
                                    for p in sorted(args.model.rglob("*")) if p.is_file()}
    print(json.dumps(report, ensure_ascii=False, indent=2))
    if report["correct_cited_paths"] != len(report["positive_queries"]) or not report["control"]["correct"]:
        sys.exit("One or more frozen top-1 evidence or abstention checks failed.")


if __name__ == "__main__":
    main()
