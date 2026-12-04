"""Measure reconciliation when the second delivery introduces previously unknown manual names."""
import argparse
import hashlib
import json
from pathlib import Path
import runpy
import tempfile
from time import perf_counter_ns

from r08_manual_writes import FIXTURE, document, elapsed, load_workload, relation_counts, verify_links, verify_original
from review_service import Server, configuration, require, summarize


def canonical(rows):
    return {(r["subject"]["name"], r["predicate"], r["object"]["name"], s["key"],
             s["location"]["Lines"]["first"], s["location"]["Lines"]["last"])
            for r in rows for s in r["sources"]}


def import_batch(server, docs):
    receipts = {}
    for d in docs:
        receipt = server.call("corpus_import", document=d)
        require(receipt["written"], f"expected new source version {d['key']}")
        receipts[d["key"]] = receipt
    return receipts


def reference_graph(binary, directory):
    base, added, _ = load_workload(directory)
    with tempfile.TemporaryDirectory(prefix="arco-manual-reference-") as work:
        with Server(binary, configuration(work)) as server:
            receipts = import_batch(server, base + added)
            rows, counts = relation_counts(server)
            verify_links(rows, {d["key"]: d for d in base + added}, receipts)
    return canonical(rows), counts


def trial(binary, records, originals, helpers, reference):
    base = [r for r in records if r["stage"] == "base"]
    incoming = [r for r in records if r["stage"] == "add"]
    require(len(base) == 10 and len(incoming) == 20, "two successive deliveries of 10 and 20")
    index = helpers["make_index"](base)

    def prepare(record):
        return document(record, originals[record["key"]],
                        lambda r, line: helpers["explicit_links"](r, line, index))

    def verify_state(server):
        rows, state = relation_counts(server)
        identities = verify_links(rows, active, receipts)
        return rows, state, identities

    times = {}
    with tempfile.TemporaryDirectory(prefix="arco-manual-growing-") as work:
        with Server(binary, configuration(work)) as server:
            server.call("vault_mount")
            old = [prepare(r) for r in base]
            active = {d["key"]: d for d in old}
            receipts = import_batch(server, old)
            _, initial, _ = verify_state(server)
            index.update(helpers["make_index"](incoming))
            new = [prepare(r) for r in incoming]
            receipts.update(import_batch(server, new))
            active.update((d["key"], d) for d in new)
            before, pre_state, old_ids = verify_state(server)
            missing = reference - canonical(before)
            require(missing and canonical(before) <= reference, "later targets still missing")
            require(all(subject in {r["key"] for r in base} and target in {r["key"] for r in incoming}
                        for subject, _, target, *_ in missing), "only links from old sources to newcomers")
            old_receipts = receipts.copy()

            start = perf_counter_ns()
            rescanned = [prepare(r) for r in base]
            changes = [d for d in rescanned if d["claims"] != active[d["key"]]["claims"]]
            times["scan_select_ten_in_memory_ms"] = elapsed(start)
            start = perf_counter_ns()
            writes = import_batch(server, changes)
            times["resubmit_changed_sources_via_mcp_ms"] = elapsed(start)

            receipts.update(writes)
            active.update((d["key"], d) for d in changes)
            final, final_state, final_ids = verify_state(server)
            require(canonical(final) == reference, "same complete triples and key/line citations as fixed catalog")
            require(all(final_ids[k] == uid for k, uid in old_ids.items()), "stable known entity UIDs")
            historic, _ = relation_counts(server, revision=pre_state["revision"])
            require(historic == before, "unresolved pre-reconciliation cut preserved")
            for d in changes:
                key = d["key"]
                require(receipts[key]["document"] != old_receipts[key]["document"], "new source version")
                verify_original(server, d, old_receipts[key])
                verify_original(server, d, receipts[key])
            require(final_state["revision"] == pre_state["revision"] + len(changes),
                    "one effective revision per changed source")
    details = {
        "base_state": initial, "after_add_before_rescan": pre_state, "after_rescan": final_state,
        "rescanned_sources": len(base), "guided_reimports": [d["key"] for d in changes],
        "resubmitted_segments": sum(len(d["segments"]) for d in changes),
        "rescanned_input_bytes": sum(len(originals[r["key"]]) for r in base),
        "links_recovered": [{"source": s, "predicate": p, "target": t, "citation_key": key, "line": line}
                            for s, p, t, key, line, _ in sorted(missing)],
        "preserved_entity_uids": len(old_ids),
        "source_versions_unchanged_during_rescan": len(receipts) - len(writes),
    }
    return details, times


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("corpus", type=Path)
    parser.add_argument("--repeats", type=int, default=3)
    args = parser.parse_args()
    require(args.repeats > 0, "positive repetition count")
    manifest = (FIXTURE / "manifest.json").read_bytes()
    records = json.loads(manifest)["documents"]
    originals = {r["key"]: (args.corpus / r["file"]).read_bytes() for r in records}
    require(all(hashlib.sha256(originals[r["key"]]).hexdigest() == r["sha256"] for r in records),
            "hash-pinned originals")
    helpers = runpy.run_path(str(FIXTURE / "prepare.py"))
    reference, reference_state = reference_graph(args.binary, args.corpus)
    trials = [trial(args.binary, records, originals, helpers, reference) for _ in range(args.repeats)]
    details = trials[0][0]
    require(all(result == details for result, _ in trials), "replicas agree")
    samples = {key: [t[key] for _, t in trials] for key in trials[0][1]}
    print(json.dumps({"binary_sha256": hashlib.sha256(args.binary.read_bytes()).hexdigest(),
                      "manifest_sha256": hashlib.sha256(manifest).hexdigest(),
                      "scenario": "The adapter knows only the names delivered in each cohort. After the 20 arrive, "
                                  "it rescans the 10 originals in RAM and resubmits changed claims only. "
                                  "The core does not discover newly resolvable links on its own.",
                      "reference": reference_state, **details, "batch_times_ms": samples,
                      "latency": summarize(samples)}, indent=2))


if __name__ == "__main__":
    main()
