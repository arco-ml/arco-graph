#!/usr/bin/env python3
"""Time one warm query at a time against the frozen C1/C5 retrieval runs.

python r08_query_timing.py EMBED_DIR questions.json c0.json c0-times.json \
    --c1 c1.json --c5 c5.json > query-times.json

The CPU encoder must already be local. C5 adds the native C0 time for the same
question to each separately measured expansion. Model and corpus loading,
warm-up and comparisons against the frozen runs are outside the measured times.
"""
import argparse
from collections import defaultdict
from importlib.metadata import version
import json
import math
from pathlib import Path
import platform
import time

from r08_vectors import expand, rank, stored


def load(path):
    return json.loads(Path(path).read_text(encoding="utf-8"))


def percentiles(values):
    ordered = sorted(values)
    return {"samples": len(ordered),
            "p50_ms": ordered[math.ceil(0.50 * len(ordered)) - 1],
            "p95_ms": ordered[math.ceil(0.95 * len(ordered)) - 1]}


def measure(questions, c0_ms, methods, references, k):
    raw = {}
    classes = defaultdict(list)
    for row in questions:
        key = row["id"]
        classes[row["class"]].append(key)
        raw[key] = {"class": row["class"], "c0_ms": c0_ms[key], "c1_ms": [],
                    "c5_expand_ms": [], "c5_including_c0_ms": []}
        for run in methods.values():
            run(row)

    mismatches = {name: {"order": set(), "membership": set()} for name in methods}
    for trial in range(4):
        for pos, row in enumerate(questions):
            key = row["id"]
            order = ("C1", "C5") if (trial + pos) % 2 == 0 else ("C5", "C1")
            for name in order:
                run = methods[name]
                start = time.perf_counter_ns()
                result = run(row)
                elapsed = (time.perf_counter_ns() - start) / 1e6
                if name == "C1":
                    raw[key]["c1_ms"].append(elapsed)
                else:
                    raw[key]["c5_expand_ms"].append(elapsed)
                    raw[key]["c5_including_c0_ms"].append(elapsed + c0_ms[key])
                expected = references[name][key][:k]
                if result != expected:
                    mismatches[name]["order"].add(key)
                    if set(result) != set(expected):
                        mismatches[name]["membership"].add(key)

    def summary(keys):
        return {
            "questions": len(keys), "c0": percentiles([c0_ms[key] for key in keys]),
            **{metric: percentiles([v for key in keys for v in raw[key][metric]])
               for metric in ("c1_ms", "c5_expand_ms", "c5_including_c0_ms")},
        }

    return {
        "all": summary(list(raw)),
        "by_class": {group: summary(keys) for group, keys in sorted(classes.items())},
        "top_k_check": {name: {"questions_with_any_rank_difference": len(diff["order"]),
                               "question_ids": sorted(diff["order"]),
                               "questions_with_different_members": len(diff["membership"])}
                        for name, diff in mismatches.items()},
        "by_question": raw,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("vectors")
    parser.add_argument("questions")
    parser.add_argument("c0")
    parser.add_argument("c0_timings")
    parser.add_argument("--c1", required=True, help="frozen r08_vectors search run")
    parser.add_argument("--c5", required=True, help="frozen r08_vectors expand run (3 seeds)")
    args = parser.parse_args()
    questions = load(args.questions)["questions"]
    seeds = load(args.c0)["results"]
    native = load(args.c0_timings)
    c0_ms = native["warm_query_ms"]
    k = native["k"]
    index, passages, _ = stored(args.vectors)
    ids = index["passages"]
    keys = {row["id"] for row in questions}
    if not keys or len(keys) != len(questions) or keys != set(index["questions"]):
        parser.error("questions must be nonempty, unique and match the embedding index")
    if set(seeds) != keys or set(c0_ms) != keys or native["passages"] != len(ids) or k <= 0:
        parser.error("C0 run and timings must cover the same corpus and questions")
    if any(not math.isfinite(ms) or ms < 0 for ms in c0_ms.values()):
        parser.error("C0 query times must be finite and nonnegative")
    references = {}
    for name, path, system in (("C1", args.c1, f"C1:{index['model']}"),
                               ("C5", args.c5, f"C5:{index['model']}:seeds=3")):
        run = load(path)
        if run["system"] != system or set(run["results"]) != keys:
            parser.error(f"{name} run must match the encoder, seed configuration and questions")
        for key, ranked in run["results"].items():
            expected = min(k, len(ids)) if name == "C1" or seeds[key] else 0
            if len(ranked[:k]) != expected:
                parser.error(f"{name} reference has an incompatible cutoff for {key}")
        references[name] = run["results"]

    from sentence_transformers import SentenceTransformer
    import torch

    model = SentenceTransformer(index["model"], device="cpu", local_files_only=True)

    def c1(row):
        vector = model.encode(row["text"], prompt=index.get("query_prompt"), normalize_embeddings=True)
        return rank(vector[None, :], passages, ids, k)[0]

    def c5(row):
        key = row["id"]
        return expand(seeds, [key], ids, passages, 3, k)[key]

    report = measure(questions, c0_ms, {"C1": c1, "C5": c5}, references, k)
    print(json.dumps({
        "model": index["model"], "query_prompt": index.get("query_prompt"), "k": k, "seed_count": 3,
        "warmup_passes": 1, "repetitions": 4, "device": "cpu", "torch_threads": torch.get_num_threads(),
        "platform": platform.platform(), "python": platform.python_version(),
        "versions": {p: version(p) for p in ("numpy", "torch", "sentence-transformers")},
        "percentiles": "nearest rank over query observations; one native C0 observation per question",
        "timing": "C1 encodes and ranks one question. C5 adds its one native C0 time to each expansion.",
        **report}, indent=2, ensure_ascii=False, allow_nan=False))


if __name__ == "__main__":
    main()
