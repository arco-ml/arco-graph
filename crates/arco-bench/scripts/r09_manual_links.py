#!/usr/bin/env python3
"""Verify and time native document references on 10 + 20 hash-pinned public manuals."""
import argparse
from collections import Counter
import hashlib
import json
import os
from pathlib import Path
import platform
import runpy
import statistics
import subprocess
import sys
import tempfile
from time import perf_counter_ns

from r08_manual_writes import FIXTURE, STAGES, elapsed
from review_service import configuration, require


def logical_key(record):
    # Keep one publication per namespace even for two repositories with the same owner.
    namespace = record["repository"].replace("/", "--")
    return f"{namespace}/{record['path']}"


def inputs(directory):
    records = json.loads((FIXTURE / "manifest.json").read_bytes())["documents"]
    keys = {r["key"]: logical_key(r) for r in records}
    raw = {r["key"]: (directory / r["file"]).read_bytes() for r in records}
    require(all(hashlib.sha256(raw[r["key"]]).hexdigest() == r["sha256"] for r in records),
            "frozen original bytes")
    # This independent R08 adapter builds the oracle only. Its output never reaches Arco.
    extract_expected = runpy.run_path(str(FIXTURE / "prepare.py"))["explicit_links"]
    expected = {(logical_key(r), keys[target], n) for r in records
                for n, line in enumerate(raw[r["key"]].decode("utf-8-sig").splitlines(), 1)
                for target in extract_expected(r, line)}
    original = raw["convert"].decode().splitlines(keepends=True)
    require(original[3].count("`magick`") == 1, "unique reference on convert line 4")
    original[3] = original[3].replace("`magick`", "another manual")
    return records, raw, expected, "".join(original).encode()


def cli(binary, config, session, *args):
    return json.loads(subprocess.check_output([binary, "cli", config, session, *map(str, args)]))


def import_file(binary, config, key, file):
    command = [binary, "cli", config, "writer", "import", "v", "0", key, file, "public", "0"]
    if not hasattr(os, "wait4"):
        return json.loads(subprocess.check_output(command)), None
    with subprocess.Popen(command, stdout=subprocess.PIPE) as process:
        raw = process.stdout.read()
        _, status, usage = os.wait4(process.pid, 0)
        process.returncode = os.waitstatus_to_exitcode(status)
        if process.returncode:
            raise subprocess.CalledProcessError(process.returncode, command, output=raw)
    units_per_mib = 1024 ** 2 if sys.platform == "darwin" else 1024
    return json.loads(raw), round(usage.ru_maxrss / units_per_mib, 3)


def trial(binary, records, raw, expected, edited, baseline):
    stages = {"base10": [r for r in records if r["stage"] == "base"],
              "add20": [r for r in records if r["stage"] == "add"]}
    stages["identical20"] = stages["add20"]
    stages["change1"] = [next(r for r in records if r["key"] == "convert")]
    require(len(stages["base10"]) == 10 and len(stages["add20"]) == 20
            and stages["change1"][0] in stages["add20"], "frozen 10 + 20 sequence")
    keys = {r["key"]: logical_key(r) for r in records}
    base = {logical_key(r) for r in stages["base10"]}
    base_expected = {row for row in expected if {row[0], row[1]} <= base}
    new_targets = {row for row in expected if row[0] in base and row[1] not in base}
    require(new_targets == {(keys[src], keys[dst], n) for src, dst, n in (
        ("magick", "convert", 4), ("magick", "mogrify", 5),
        ("magick-convert", "convert", 4), ("vlc", "mpv", 4))}, "four delayed references")
    withdrawn = (keys["convert"], keys["magick"], 4)
    require(withdrawn in expected, "present reference to withdraw")
    receipts, times, saved, states, reads, peak_mib = {}, {}, {}, {}, {}, {}

    def verify_rows(rows, wanted):
        found = set()
        for row in rows:
            src, dst, n = row["source_key"], row["target_key"], row["line"]
            require((src, dst, n) in wanted, f"unexpected document link {src} -> {dst}:{n}")
            require((row["source_revision"], row["source_uid"]) ==
                    (receipts[src]["revision"], receipts[src]["document"]),
                    f"physical source version of {src}:{n}")
            require(row["target_uid"] == receipts[dst]["document"], f"target version of {dst}")
            found.add((src, dst, n))
        require(found == wanted and len(rows) == len(found),
                f"missing or duplicate references: {wanted - found}")

    with tempfile.TemporaryDirectory(prefix="arco-r09-manuals-") as work:
        root = Path(work)
        config = configuration(work)
        if not baseline:
            settings = json.loads(config.read_bytes())
            settings["vaults"]["v"]["document_reference_profile"] = "tldr"
            config.write_text(json.dumps(settings))
        for stage, batch in stages.items():
            latencies, memory, writes = [], [], 0
            for record in batch:
                # Only this file is available under the supplied path during the call.
                # A later destination cannot reopen a prior source at its import path.
                with tempfile.TemporaryDirectory(dir=root) as staging:
                    file = Path(staging) / Path(record["path"]).name
                    key = logical_key(record)
                    file.write_bytes(edited if stage == "change1" else raw[record["key"]])
                    start = perf_counter_ns()
                    result, peak = import_file(binary, config, key, file)
                    latencies.append(elapsed(start))
                    if peak is not None:
                        memory.append(peak)
                require(result["written"] == (stage != "identical20"), f"{stage}: {key} write")
                if stage == "identical20":
                    require((result["document"], result["revision"]) ==
                            (receipts[key]["document"], receipts[key]["revision"]), f"replay {key}")
                if stage == "change1":
                    require(result["document"] != receipts[key]["document"], "new convert version")
                writes += int(result["written"])
                receipts[key] = result
            times[stage] = latencies
            peak_mib[stage] = max(memory, default=None)
            head = max(r["revision"] for r in receipts.values())
            require(head == {"base10": 10, "add20": 30, "identical20": 30, "change1": 31}[stage],
                    f"{stage}: only explicit import writes advanced the vault revision")
            states[stage] = {"writes": writes, "revision": head}
            if baseline:
                # The older binary predates document-links. Inspect its ordinary relation view.
                query = json.dumps({"vault": "v", "branch": 0, "limit": 1000})
                previous = cli(binary, config, "reader", "call", "corpus_relations", query)
                require(previous["revision"] == head and len(previous["relations"]) < 1000,
                        "complete baseline relation view")
                require(all(r["predicate"] != "references_document" for r in previous["relations"]),
                        "baseline predates the native document relation")
                states[stage].update(edges=0, citations=0)
                continue
            start = perf_counter_ns()
            response = cli(binary, config, "reader", "document-links", "v", 0)
            reads[stage] = elapsed(start)
            require(response["revision"] == head, "no additional revisions for reconciliation")
            wanted = base_expected if stage == "base10" else expected
            if stage == "change1":
                wanted = expected - {withdrawn}
            verify_rows(response["links"], wanted)
            edges = {(s, t) for s, t, _ in wanted}
            states[stage].update(edges=len(edges), citations=len(wanted))
            saved[stage] = response
        if not baseline:
            require(saved["add20"] == saved["identical20"], "full visible result identical on replay")
            for stage in ("base10", "add20"):
                old = saved[stage]
                restored = cli(binary, config, "reader", "document-links", "v", 0, old["revision"])
                require(restored == old, f"{stage} historical result after edit, including versioned UIDs")
            query = json.dumps({"vault": "v", "branch": 0, "target_key": keys["mpv"]})
            start = perf_counter_ns()
            incoming = cli(binary, config, "reader", "call", "corpus_document_links", query)
            reads["incoming_mpv"] = elapsed(start)
            verify_rows(incoming["links"], {(keys["vlc"], keys["mpv"], 4)})
            hop = json.dumps({"vault": "v", "branch": 0, "uid": receipts[keys["vlc"]]["document"],
                              "direction": "Forward", "hops": 1, "predicate": "references_document"})
            start = perf_counter_ns()
            neighbors = cli(binary, config, "reader", "call", "graph_traverse", hop)
            reads["one_hop_vlc"] = elapsed(start)
            require(neighbors["uids"] == [receipts[keys["mpv"]]["document"]], "native graph hop vlc -> mpv")
        size = sum(f.stat().st_size for f in (root / "vault").rglob("*") if f.is_file())
    return times, states, reads, size, peak_mib


def aggregate(trials):
    require(all(t[1] == trials[0][1] for t in trials), "repeatable counts and revisions")
    totals = {s: [round(sum(t[0][s]), 4) for t in trials] for s in STAGES}
    return {"stages": trials[0][1], "batch_ms": totals,
            "median_batch_ms": {s: statistics.median(v) for s, v in totals.items()},
            "read_ms": {s: [round(t[2][s], 4) for t in trials] for s in trials[0][2]},
            "vault_bytes": [t[3] for t in trials],
            "peak_importer_rss_mib": {s: [t[4][s] for t in trials] for s in STAGES}}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("corpus", type=Path)
    parser.add_argument("--baseline-binary", type=Path,
                        help="Measure the same CLI writes on a release predating native links")
    parser.add_argument("--repeats", type=int, default=3)
    args = parser.parse_args()
    require(args.repeats > 0, "positive repetition count")
    records, raw, expected, edited = inputs(args.corpus)
    counts = Counter(src.split("/", 1)[0] for src, dst in {(s, t) for s, t, _ in expected})
    require(counts == {"tldr-pages--tldr": 23, "obsidianmd--obsidian-help": 1,
                       "datacarpentry--spreadsheet-ecology-lesson": 1}
            and len(expected) == 28, "25 reference pairs from 28 citations")
    binaries = {"native": args.binary}
    if args.baseline_binary:
        binaries["baseline"] = args.baseline_binary
    results = {name: [] for name in binaries}
    for i in range(args.repeats):
        for name in (list(binaries) if i % 2 == 0 else list(reversed(binaries))):
            results[name].append(trial(binaries[name], records, raw, expected, edited, name == "baseline"))
    print(json.dumps({"platform": platform.platform(),
                      "configuration": "Buffer, single serial CLI writer, process restart per call, unmanaged OS caches",
                      "measurement": "File read through CLI response. Temporary copy and validation excluded. "
                                     "Baseline measures writes without native documentary links. "
                                     "Peak RSS is the largest individual importer in each batch (MiB, POSIX). "
                                     "Vault size is the sum of on-disk files after closing the final CLI process.",
                      "manifest_sha256": hashlib.sha256((FIXTURE / "manifest.json").read_bytes()).hexdigest(),
                      "binary_sha256": {k: hashlib.sha256(v.read_bytes()).hexdigest() for k, v in binaries.items()},
                      "initial_sources_resubmitted_after_add20": 0,
                      "newly_resolved_old_citations": 4, "distinct_prior_sources": 3,
                      "edge_counts_by_publication": counts,
                      "results": {name: aggregate(trials) for name, trials in results.items()}}, indent=2))


if __name__ == "__main__":
    main()
