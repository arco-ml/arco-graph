#!/usr/bin/env python3
"""Score a frozen R03 corpus via graphd CLI import and MCP stdio on disposable Fjall vaults."""
import argparse
from collections import defaultdict
import hashlib
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from review_service import Server, configuration


def raw_triple(row):
    return (row["subject"]["kind"], row["subject"]["name"], row["predicate"],
            row["object"]["kind"], row["object"]["name"])


def triple(row):
    labels = raw_triple(row)
    if not all(isinstance(label, str) and label.strip() for label in labels):
        raise ValueError(f"expected nonempty text labels: {labels!r}")
    return tuple(label.strip().casefold() for label in labels)


def evidence(row):
    if type(row["line"]) is not int:
        raise ValueError(f"line must be a one-based integer: {row['line']!r}")
    return (triple(row), row["line"])


def readable(item):
    (sk, sn, predicate, ok, on), line = item
    return {"subject": {"kind": sk, "name": sn}, "predicate": predicate,
            "object": {"kind": ok, "name": on}, "line": line}


def validate(documents):
    names = set()
    ids = set()
    for doc in documents:
        key, name = doc["id"], doc["filename"]
        if not key or key in ids or not name or Path(name).name != name or name in names:
            raise ValueError(f"duplicate key/filename or non-local filename: {key}, {name}")
        ids.add(key)
        names.add(name)
        line_count = len(doc["text"].splitlines())
        for field in ("expected", "negative_controls"):
            seen = set()
            for row in doc.get(field, []):
                t, n = evidence(row)
                if (t, n) in seen or not 1 <= n <= line_count:
                    raise ValueError(f"invalid {field} annotation in {key}: {t!r}, line {n}")
                seen.add((t, n))
        if set(map(evidence, doc["expected"])) & set(map(evidence, doc.get("negative_controls", []))):
            raise ValueError(f"same citation labelled positive and negative in {key}")


def metrics(tp, fp, fn):
    return {"tp": tp, "fp": fp, "fn": fn,
            "precision": tp / (tp + fp) if tp + fp else None,
            "recall": tp / (tp + fn) if tp + fn else None}


def aggregate(rows, field):
    counts = [row[field] for row in rows]
    totals = metrics(*(sum(c[k] for c in counts) for k in ("tp", "fp", "fn")))
    for name in ("precision", "recall"):
        defined = [c[name] for c in counts if c[name] is not None]
        totals[f"macro_{name}"] = sum(defined) / len(defined) if defined else None
        totals[f"macro_{name}_documents"] = len(defined)
    return totals


def score(documents, relations, receipts):
    # Score each asserted triple at each reported source. The same edge can be
    # supported by different documents, or by multiple lines in a document.
    by_uid = {r["document"]: key for key, r in receipts.items()}
    predictions = defaultdict(list)
    for row in relations:
        if not row["sources"]:
            raise ValueError("relation has no source to attribute")
        for cite in row["sources"]:
            key = by_uid.get(cite["document"], cite["key"])
            if key not in receipts:
                raise ValueError(f"citation has unknown document and key: {cite}")
            receipt = receipts[key]
            correct_source = (cite["key"] == key and cite["document"] == receipt["document"]
                              and cite["branch"] == 0 and cite["revision"] == receipt["revision"])
            predictions[key].append((row, correct_source, cite))

    details = []
    for doc in documents:
        key = doc["id"]
        reference = {evidence(row): readable((raw_triple(row), row["line"])) for row in doc["expected"]}
        gold = set(reference)
        gold_triples = {t for t, _ in gold}
        line_count = len(doc["text"].splitlines())
        correct = set()
        extras, bad_citations, emitted, violations = [], [], [], []
        actual_triples = set()
        negatives = {evidence(row): row for row in doc.get("negative_controls", [])}
        # Match intervals in order of ending line, giving each the earliest
        # unclaimed gold line it covers. This also handles overlapping citations.
        def span_order(prediction):
            last = prediction[2]["location"].get("Lines", {}).get("last")
            return last if type(last) is int else math.inf

        for row, valid, cite in sorted(predictions[key], key=span_order):
            t = triple(row)
            span = cite["location"].get("Lines", {})
            first, last = span.get("first"), span.get("last")
            resolved = type(first) is int and type(last) is int and 1 <= first <= last <= line_count
            n = first if resolved and first == last else None
            actual_triples.add(t)
            entry = {**readable((raw_triple(row), n)), "source": {"key": cite["key"], "location": cite["location"]}}
            if not valid:
                # Keep the mismatched pointer for diagnosis. Valid local IDs have
                # already been checked against the import receipt and can differ
                # when comparing profiles which create different numbers of nodes.
                entry["invalid_source"] = cite
            emitted.append(entry)
            covered = [line for claim, line in gold - correct if t == claim and valid and resolved
                       and first <= line <= last]
            if covered:
                correct.add((t, min(covered)))
            else:
                extras.append(entry)
                if t in gold_triples:
                    bad_citations.append(entry)
            for (neg, expected_line), control in negatives.items():
                if t == neg and (t not in gold_triples or resolved and first <= expected_line <= last):
                    violations.append({"control": readable((raw_triple(control), expected_line)),
                                       "reason": control.get("reason", ""), "emitted": entry})
        missing = gold - correct
        details.append({
            "id": key, "domain": doc["domain"], "format": doc.get("format", "unspecified"),
            "sha256": hashlib.sha256(doc["text"].encode("utf-8")).hexdigest(),
            "strict": metrics(len(correct), len(extras), len(missing)),
            "triple_only": metrics(len(gold_triples & actual_triples), len(actual_triples - gold_triples),
                                   len(gold_triples - actual_triples)),
            "imported_claims": receipts[key]["claims"], "gold": len(gold),
            "positive_citations": [reference[x] for x in sorted(correct)],
            "false_positives": extras, "false_negatives": [reference[x] for x in sorted(missing)],
            "citation_errors_on_expected_triples": bad_citations, "predictions": emitted,
            "negative_controls": len(negatives), "negative_violations": violations,
        })

    def summary(group):
        return {"documents": len(group), "strict": aggregate(group, "strict"),
                "triple_only": aggregate(group, "triple_only"),
                "documents_with_predictions": sum(bool(r["predictions"]) for r in group),
                "documents_with_true_positive": sum(bool(r["strict"]["tp"]) for r in group),
                "negative_controls": sum(r["negative_controls"] for r in group),
                "negative_violations": sum(len(r["negative_violations"]) for r in group),
                "citation_errors_on_expected_triples":
                    sum(len(r["citation_errors_on_expected_triples"]) for r in group)}

    return {"overall": summary(details), "by_domain": {
        k: summary([r for r in details if r["domain"] == k]) for k in sorted({r["domain"] for r in details})
    }, "by_format": {
        k: summary([r for r in details if r["format"] == k]) for k in sorted({r["format"] for r in details})
    }, "documents": details}


def import_cli(binary, config, key, file):
    # wait4 gives the importer's own high-water RSS (including opening and
    # closing Fjall). Temporary output files avoid a full pipe before wait4.
    with tempfile.TemporaryFile() as stdout, tempfile.TemporaryFile() as stderr:
        start = time.perf_counter_ns()
        with subprocess.Popen([binary, "cli", config, "writer", "import", "v", "0", key,
                               file, "public", "0"], stdout=stdout, stderr=stderr) as child:
            peak_mib = None
            if hasattr(os, "wait4"):
                _, status, usage = os.wait4(child.pid, 0)
                child.returncode = os.waitstatus_to_exitcode(status)
                peak_mib = usage.ru_maxrss / (1024 ** 2 if sys.platform == "darwin" else 1024)
            else:
                child.wait()
            ms = (time.perf_counter_ns() - start) / 1e6
            if child.returncode:
                stderr.seek(0)
                raise RuntimeError(f"import {key} failed ({child.returncode}): {stderr.read().decode()}")
        stdout.seek(0)
        return json.load(stdout), ms, peak_mib


def run(binary, documents, directory, profile, warm_queries):
    config = configuration(directory)
    if profile is not None:
        settings = json.loads(config.read_text(encoding="utf-8"))
        settings["vaults"]["v"]["extraction_profile"] = profile
        config.write_text(json.dumps(settings), encoding="utf-8")
    inputs = Path(directory) / "inputs"
    inputs.mkdir()
    receipts, imports = {}, []
    for doc in documents:
        key = doc["id"]
        file = inputs / doc["filename"]
        file.write_bytes(doc["text"].encode("utf-8"))
        receipt, ms, peak = import_cli(binary, config, key, file)
        if not receipt["written"]:
            raise ValueError(f"fresh import did not write {key}")
        receipts[key] = receipt
        imports.append({"document": key, "receipt": receipt, "ms": ms, "peak_mib": peak})
    # Check that all citations survived a restart. The query timer starts after
    # the MCP handshake, and includes serving, decoding and transport over stdio.
    times = []
    with Server(binary, config, session="reader") as api:
        rows = None
        for _ in range(warm_queries + 1):
            start = time.perf_counter_ns()
            current = api.call("corpus_relations", branch=0, limit=1000)["relations"]
            times.append((time.perf_counter_ns() - start) / 1e6)
            if len(current) >= 1000:
                raise ValueError("corpus_relations reached the result cap; evaluation incomplete")
            if rows is not None and current != rows:
                raise ValueError("unstable repeated response on unchanged vault")
            rows = current
    return score(documents, rows, receipts), {
        "imports": imports, "query_after_reopen_ms": times[0], "warm_queries_ms": times[1:],
        "query_process_peak_mib": api.peak_mib,
    }


def distribution(values):
    ordered = sorted(values)
    return {"n": len(ordered), **{
        f"p{q}": ordered[math.ceil(q / 100 * len(ordered)) - 1] for q in (50, 95, 99)
    }}


def summarize_run(binary, fixture_sha, profile, quality, samples):
    imports = [d for sample in samples for d in sample["imports"]]
    performance = {
        "import_cli_ms": distribution([d["ms"] for d in imports]),
        "first_import_new_vault_ms": distribution([s["imports"][0]["ms"] for s in samples]),
        "query_after_reopen_ms": distribution([s["query_after_reopen_ms"] for s in samples]),
        "query_warm_ms": distribution([m for s in samples for m in s["warm_queries_ms"]]),
        "rounds": samples,
    }
    if len(samples[0]["imports"]) > 1:
        performance["import_reopened_vault_ms"] = distribution(
            [d["ms"] for s in samples for d in s["imports"][1:]])
    peaks = [d["peak_mib"] for d in imports]
    if all(v is not None for v in peaks):
        performance["max_import_process_rss_mib"] = max(peaks)
    return {"binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
            "fixture_sha256": fixture_sha, "profile": profile or "default",
            "quality": quality, "performance": performance}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("fixture", type=Path)
    parser.add_argument("--sha256", required=True, help="published pre-evaluation SHA-256 of fixture")
    parser.add_argument("--profile", choices=["compatibility", "structural"],
                        help="explicit per-vault extraction profile; omitted uses default")
    parser.add_argument("--compare-baseline", type=Path,
                        help="also run a baseline binary and all candidate profiles in rotating order")
    parser.add_argument("--rounds", type=int, default=3)
    parser.add_argument("--warm-queries", type=int, default=10)
    args = parser.parse_args()
    if args.rounds < 1 or args.warm_queries < 1:
        parser.error("rounds and warm queries must be positive")
    if args.compare_baseline and args.profile:
        parser.error("--compare-baseline tests all profiles; omit --profile")
    raw = args.fixture.read_bytes()
    if hashlib.sha256(raw).hexdigest() != args.sha256:
        parser.error("fixture SHA-256 differs from frozen annotation")
    documents = json.loads(raw)["documents"]
    if not documents:
        parser.error("empty fixture")
    validate(documents)
    binary = args.binary.resolve(strict=True)
    variants = {"single": (binary, args.profile)}
    if args.compare_baseline:
        variants = {
            "before": (args.compare_baseline.resolve(strict=True), None),
            "after-default": (binary, None),
            "after-compatibility": (binary, "compatibility"),
            "after-structural": (binary, "structural"),
        }
    phases = list(variants)
    quality, samples, schedule = {}, defaultdict(list), []
    for run_number in range(args.rounds):
        shift = run_number % len(phases)
        order = phases[shift:] + phases[:shift]
        schedule.append(order)
        for phase in order:
            path, profile = variants[phase]
            with tempfile.TemporaryDirectory(prefix="arco-r03-") as directory:
                result, sample = run(path, documents, directory, profile, args.warm_queries)
            if phase in quality and quality[phase] != result:
                raise ValueError(f"{phase} quality output changed at round {run_number + 1}")
            quality[phase] = result
            samples[phase].append(sample)
    reports = {phase: summarize_run(path, args.sha256, profile, quality[phase], samples[phase])
               for phase, (path, profile) in variants.items()}
    report = {"schedule": schedule, "variants": reports} if args.compare_baseline else reports["single"]
    print(json.dumps(report, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
