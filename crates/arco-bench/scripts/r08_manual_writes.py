#!/usr/bin/env python3
"""Measure ordinary CLI import and a controlled MCP comparison on verified public manuals."""
import argparse
from collections import Counter
from contextlib import ExitStack
import hashlib
import json
from pathlib import Path
import platform
import runpy
import statistics
import subprocess
import tempfile
from time import perf_counter_ns

from review_service import Server, configuration, require, summarize

FIXTURE = Path(__file__).resolve().parents[1] / "fixtures/r08-incremental-manuals"
STAGES = ("base10", "add20", "identical20", "change1")
LINK = "mentions_manual"


def document(record, raw, links):
    segments, claims = [], []
    subject = {"kind": "manual", "name": record["key"]}
    for number, line in enumerate(raw.decode("utf-8-sig").splitlines(), start=1):
        if not line.strip():
            continue
        index = len(segments)
        segments.append({"text": line, "location": {"Lines": {"first": number, "last": number}}})
        for target in links(record, line):
            claims.append({"segment": index, "subject": subject, "predicate": LINK,
                           "object": {"kind": "manual", "name": target}})
    return {"key": record["key"], "title": Path(record["file"]).stem, "ring": "Public",
            "scope": 0, "original": list(raw), "segments": segments, "claims": claims}


def one_changed(record, previous, base_keys, links):
    """Withdraw exactly one cited mention of an existing manual; keep physical line numbers."""
    targets = Counter(c["object"]["name"] for c in previous["claims"])
    for claim in previous["claims"]:
        target = claim["object"]["name"]
        if targets[target] != 1 or target not in base_keys:
            continue
        location = previous["segments"][claim["segment"]]["location"]["Lines"]["first"]
        lines = bytes(previous["original"]).decode().splitlines(keepends=True)
        token = f"`{target}`"
        if token not in lines[location - 1]:
            continue
        lines[location - 1] = lines[location - 1].replace(token, "another manual", 1)
        updated = document(record, "".join(lines).encode(), links)
        if updated["claims"] == [c for c in previous["claims"] if c != claim]:
            return updated
    return None


def load_workload(directory):
    """Return base, additions and one replacement as complete corpus_import documents."""
    records = json.loads((FIXTURE / "manifest.json").read_text())["documents"]
    links = runpy.run_path(str(FIXTURE / "prepare.py"))["explicit_links"]
    base, additions = [], []
    for record in records:
        raw = (directory / record["file"]).read_bytes()
        require(hashlib.sha256(raw).hexdigest() == record["sha256"], record["key"])
        (base if record["stage"] == "base" else additions).append(document(record, raw, links))
    require((len(base), len(additions)) == (10, 20), "10 initial manuals and 20 additions")
    by_key = {r["key"]: r for r in records}
    base_keys = {d["key"] for d in base}
    # Prefer an edit which preserves another relation in the same source.
    for old in sorted(additions, key=lambda doc: -len({c["object"]["name"] for c in doc["claims"]})):
        changed = one_changed(by_key[old["key"]], old, base_keys, links)
        if changed:
            return base, additions, changed
    raise ValueError("the sample must contain a removable literal reference to an initial manual")


def elapsed(start):
    return (perf_counter_ns() - start) / 1e6


def relation_counts(server, revision=None):
    cut = {} if revision is None else {"revision": revision}
    response = server.call("corpus_relations", limit=1000, **cut)
    rows = response["relations"]
    require(len(rows) < 1000, "exhaustive relation result")
    nodes = server.call("graph_pattern_intersect", pattern={"Status": "Extracted"}, **cut)["uids"]
    return rows, {"revision": response["revision"], "visible_extracted_nodes": len(nodes),
                  "distinct_triples": len(rows), "citations": sum(len(r["sources"]) for r in rows)}


def verify_links(rows, active, receipts):
    expected, actual, entities = set(), set(), {}
    for key, doc in active.items():
        for c in doc["claims"]:
            line = doc["segments"][c["segment"]]["location"]["Lines"]["first"]
            receipt = receipts[key]
            expected.add((key, LINK, c["object"]["name"], receipt["document"], receipt["revision"], line))
    for row in rows:
        subject, target = row["subject"]["name"], row["object"]["name"]
        for end in ("subject", "object"):
            name, uid = row[end]["name"], row[end + "_uid"]
            require(row[end]["kind"] == "manual" and entities.setdefault(name, uid) == uid,
                    f"stable conceptual entity: {name}")
        for src in row["sources"]:
            loc = src["location"]["Lines"]
            require(src["key"] == subject and src["branch"] == 0 and loc["first"] == loc["last"],
                    f"citation location: {subject}")
            actual.add((subject, row["predicate"], target, src["document"], src["revision"], loc["first"]))
    require(actual == expected and sum(len(r["sources"]) for r in rows) == len(actual),
            "exact expected triples and versioned citations without duplicates")
    require(not set(entities.values()).intersection(r["document"] for r in receipts.values()),
            "concept UIDs distinct from document version UIDs")
    return entities


def verify_original(server, doc, receipt):
    raw = server.call("get_raw_blob", uid=receipt["document"], revision=receipt["revision"])["bytes"]
    require(raw == doc["original"], f"original bytes at revision {receipt['revision']}")


def run_trial(binary, directory, workload, mode):
    base, added, changed = workload
    samples = {}
    counts, active, receipts = {}, {}, {}
    base_keys = {d["key"] for d in base}
    with tempfile.TemporaryDirectory(prefix="arco-manual-writes-") as work:
        root = Path(work)
        config = configuration(work)
        # Keep the filename stem identical across the two CLI versions.
        edited = root / (changed["title"] + ".md")
        edited.write_bytes(bytes(changed["original"]))

        def write(server, d, stage):
            if mode != "cli_native":
                payload = d if mode == "mcp_links" else {**d, "claims": []}
                return server.call("corpus_import", document=payload)
            path = edited if stage == "change1" else directory / (d["title"] + ".md")
            return json.loads(subprocess.check_output(
                [binary, "cli", config, "writer", "import", "v", "0", d["key"], path, "public", "0"]
            ))

        saved_rows, saved_nodes, saved_uids = [], {}, {}
        old_doc = next(d for d in added if d["key"] == changed["key"])
        with ExitStack() as scope:
            persistent = None
            if mode != "cli_native":
                persistent = scope.enter_context(Server(binary, config))
                persistent.call("vault_mount")
            for stage, batch in zip(STAGES, (base, added, added, [changed])):
                times, writes = [], 0
                for d in batch:
                    start = perf_counter_ns()
                    receipt = write(persistent, d, stage)
                    times.append(elapsed(start))
                    writes += receipt["written"]
                    if stage == "identical20":
                        previous = receipts[d["key"]]
                        require(not receipt["written"] and receipt["document"] == previous["document"]
                                and receipt["revision"] == previous["revision"], "idempotent import")
                    else:
                        require(receipt["written"], f"actual write {stage}")
                    receipts[d["key"]] = receipt
                    active[d["key"]] = d
                samples[stage] = times
                with ExitStack() as reads:
                    server = persistent or reads.enter_context(Server(binary, config))
                    rows, state = relation_counts(server)
                    state.update(documents=len(active), actual_writes=writes, avoided_writes=len(batch)-writes)
                    if mode == "mcp_links":
                        ids = verify_links(rows, active, receipts)
                        require(all(ids[k] == v for k, v in saved_uids.items() if k in ids),
                                "unchanged identities across stages")
                        state["retained_entity_uids_from_previous_stage"] = len(ids.keys() & saved_uids.keys())
                        saved_uids = ids
                        state["linked_manual_entities"] = len(ids)
                        state["added_to_base_triples"] = sum(
                            r["subject"]["name"] not in base_keys and r["object"]["name"] in base_keys for r in rows
                        )
                    counts[stage] = state
                    if stage == "add20":
                        saved_rows, saved_nodes = rows, state.copy()
                        old_receipt = receipts[old_doc["key"]]
                    if stage == "identical20":
                        require(rows == saved_rows and state["revision"] == saved_nodes["revision"] and
                                state["visible_extracted_nodes"] == saved_nodes["visible_extracted_nodes"],
                                "no model, node, source or head duplication after replay")
                    if stage == "change1":
                        historic_rows, historic_state = relation_counts(server, saved_nodes["revision"])
                        require(historic_rows == saved_rows and historic_state["visible_extracted_nodes"]
                                == saved_nodes["visible_extracted_nodes"], "historical graph intact")
                        require(receipts[changed["key"]]["document"] != old_receipt["document"],
                                "new source version")
                        verify_original(server, old_doc, old_receipt)
                        verify_original(server, changed, receipts[changed["key"]])
                        if mode == "mcp_links":
                            require(len(rows) == len(saved_rows) - 1, "exactly one distinct relation retired")
                            state["edited_source_surviving_triples"] = sum(
                                r["subject"]["name"] == changed["key"] for r in rows)
        size = sum(f.stat().st_size for f in (root / "vault").rglob("*") if f.is_file())
    return {"document_ms": samples, "states": counts, "final_file_bytes": size,
            "server_peak_mib": persistent.peak_mib if persistent is not None else None}


def empty_reference(binary, added):
    with tempfile.TemporaryDirectory(prefix="arco-manual-empty-") as work:
        with Server(binary, configuration(work)) as server:
            server.call("vault_mount")
            timings, receipts = [], {}
            for doc in added:
                start = perf_counter_ns()
                receipt = server.call("corpus_import", document=doc)
                timings.append(elapsed(start))
                require(receipt["written"], "reference insert")
                receipts[doc["key"]] = receipt
            rows, counts = relation_counts(server)
            verify_links(rows, {d["key"]: d for d in added}, receipts)
    return sum(timings), counts


def extraction_cost(workload, repeats=10):
    """CPU-side document assembly on exact file bytes held in RAM, without disk or RPC."""
    records = {r["key"]: r for r in json.loads((FIXTURE / "manifest.json").read_text())["documents"]}
    helpers = runpy.run_path(str(FIXTURE / "prepare.py"))
    helpers["page_index"]()
    links = helpers["explicit_links"]
    base, added, changed = workload
    sources = [[(records[d["key"]], bytes(d["original"]), d) for d in batch]
               for batch in (base, added, added, [changed])]
    modes = [("text", lambda _record, _line: ()), ("with_links", links)]
    times = {key: {stage: [] for stage in STAGES} for key, _ in modes}
    for repetition in range(repeats):
        order = modes if repetition % 2 == 0 else reversed(modes)
        for key, extract in order:
            for stage, batch in zip(STAGES, sources):
                start = perf_counter_ns()
                inputs = [document(record, raw, extract) for record, raw, _ in batch]
                times[key][stage].append(elapsed(start))
                for doc, (_, _, expected) in zip(inputs, batch):
                    require(doc == (expected if key == "with_links" else {**expected, "claims": []}),
                            f"repeatable document assembly for {doc['key']}")
    return {"repetitions": repeats, "batch_ms": {key: summarize(rows) for key, rows in times.items()},
            "scope": "Per-batch timings from in-memory original bytes to corpus_import dictionaries, "
                     "including segmentation and original byte array conversion. No disk, network or RPC."}


def aggregate(trials):
    stats = {}
    for stage in STAGES:
        samples = [v for trial in trials for v in trial["document_ms"][stage]]
        totals = [sum(t["document_ms"][stage]) for t in trials]
        stats[stage] = {**summarize({"per_document": samples})["per_document"],
                        "per_trial_batch_ms": [round(t, 4) for t in totals],
                        "median_batch_ms": round(statistics.median(totals), 4)}
    for t in trials:
        require(t["states"] == trials[0]["states"], "equivalent states across separate vaults")
    return {"latency": stats, "states": trials[0]["states"],
            "final_file_bytes": [t["final_file_bytes"] for t in trials],
            "server_peak_mib_including_validation": [t["server_peak_mib"] for t in trials]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("corpus", type=Path)
    parser.add_argument("--repeats", type=int, default=3)
    args = parser.parse_args()
    require(args.repeats > 0, "positive repetition count")
    start = perf_counter_ns()
    work = load_workload(args.corpus)
    preparation_ms = elapsed(start)
    base, added, changed = work
    old = next(d for d in added if d["key"] == changed["key"])
    lost = next(c for c in old["claims"] if c not in changed["claims"])
    line = old["segments"][lost["segment"]]["location"]["Lines"]["first"]
    modes = ["cli_native", "mcp_text", "mcp_links"]
    raw = {mode: [] for mode in modes}
    empty = []
    for i in range(args.repeats):
        if i % 2 == 0:
            empty.append(empty_reference(args.binary, added))
        for mode in modes[i % 3:] + modes[:i % 3]:
            raw[mode].append(run_trial(args.binary, args.corpus, work, mode))
        if i % 2 == 1:
            empty.append(empty_reference(args.binary, added))
    report = {
        "platform": platform.platform(), "binary_sha256": hashlib.sha256(args.binary.read_bytes()).hexdigest(),
        "manifest_sha256": hashlib.sha256((FIXTURE / "manifest.json").read_bytes()).hexdigest(),
        "configuration": {"durability": "buffer", "fresh_vaults_per_mode": args.repeats, "reader_writer": "one serial writer",
                          "cli_profile": "binary default", "model": None},
        "measurement": "CLI: one new process per file, end to end. MCP: prepared inputs, one mounted process, JSON round-trip per file. "
                       "Per-trial batch is sum of calls; validation and fixture preparation excluded. "
                       "mcp_links adds only explicit source references to identical text segments. OS caches unmanaged.",
        "prepare_full_fixture_once_ms": round(preparation_ms, 4),
        "input_preparation": extraction_cost(work),
        "bytes": {"base": sum(len(d["original"]) for d in base), "add": sum(len(d["original"]) for d in added)},
        "segments": {"base": sum(len(d["segments"]) for d in base), "add": sum(len(d["segments"]) for d in added)},
        "edit": {"source": changed["key"], "target": lost["object"]["name"], "line": line,
                 "new_sha256": hashlib.sha256(bytes(changed["original"])).hexdigest()},
        "same_20_linked_on_empty_vault": {
            "per_trial_batch_ms": [round(t, 4) for t, _ in empty],
            "median_batch_ms": round(statistics.median(t for t, _ in empty), 4),
            "state": empty[0][1],
        },
        "modes": {mode: aggregate(trials) for mode, trials in raw.items()}
    }
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
