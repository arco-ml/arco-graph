#!/usr/bin/env python3
"""Compare two R08 retrieval runs on frozen relevance judgments and decide per question class.

python3 crates/arco-bench/scripts/r08_evaluate.py questions.json --candidate c5.json --reference c1.json --min-quality 0.5
The candidate is chosen in a class only if the lower bound of the 95% interval of its nDCG ratio
to the reference reaches the threshold and its mean nDCG reaches the declared floor. stdout is JSON.
"""
import argparse
from collections import defaultdict
import json
import math
from pathlib import Path
import random

METRICS = ("ndcg", "recall", "hit")


def ndcg(ranked, relevant, k):
    gains = (relevant.get(passage, 0) / math.log2(rank + 2) for rank, passage in enumerate(ranked[:k]))
    ideal = (grade / math.log2(rank + 2) for rank, grade in enumerate(sorted(relevant.values(), reverse=True)[:k]))
    return sum(gains) / sum(ideal)


def recall(ranked, relevant, k):
    return len(relevant.keys() & set(ranked[:k])) / len(relevant)


def hit(ranked, relevant, k):
    return float(any(passage in relevant for passage in ranked[:k]))


def validate(questions):
    seen = set()
    for question in questions:
        key = question["id"]
        if key in seen:
            raise ValueError(f"duplicate question: {key}")
        seen.add(key)
        if not question["class"].strip():
            raise ValueError(f"question without a class: {key}")
        if not question["relevant"]:
            raise ValueError(f"no relevant passage for question: {key}")
        for passage, grade in question["relevant"].items():
            if type(grade) is not int or grade < 1:
                raise ValueError(f"grade must be a positive integer: {key}, {passage}, {grade!r}")


def score_run(questions, results, k, recall_k=50):
    unknown = results.keys() - {question["id"] for question in questions}
    if unknown:
        raise ValueError(f"unknown question in run: {sorted(unknown)}")
    scores = {}
    for question in questions:
        ranked = results.get(question["id"], [])
        if len(set(ranked)) != len(ranked):
            raise ValueError(f"repeated passage in the ranking of {question['id']}")
        relevant = question["relevant"]
        scores[question["id"]] = {"ndcg": ndcg(ranked, relevant, k), "recall": recall(ranked, relevant, recall_k),
                                  "hit": hit(ranked, relevant, k)}
    return scores


def ratio_interval(candidate, reference, resamples, seed):
    """Ratio of summed scores with a 95% percentile interval, resampling questions in pairs."""
    if len(candidate) != len(reference):
        raise ValueError("scores must be paired by question")
    if not sum(reference):
        raise ValueError("reference scored zero on every question")
    rng = random.Random(seed)
    size = len(reference)
    ratios = []
    for _ in range(resamples):
        picks = [rng.randrange(size) for _ in range(size)]
        top = sum(candidate[i] for i in picks)
        bottom = sum(reference[i] for i in picks)
        ratios.append(top / bottom if bottom else math.inf if top else 1.0)
    ratios.sort()
    return (sum(candidate) / sum(reference), ratios[int(0.025 * resamples)],
            ratios[math.ceil(0.975 * resamples) - 1])


def contrast(candidate, reference, resamples, seed):
    """Summarize two aligned lists of per-question scores. Also returns the raw lower bound."""
    entry = {"questions": len(reference), "ratio": None, "interval": None}
    for name, rows in (("candidate", candidate), ("reference", reference)):
        entry[name] = {metric: sum(row[metric] for row in rows) / len(rows) for metric in METRICS}
    low = math.inf if entry["candidate"]["ndcg"] else -math.inf
    if entry["reference"]["ndcg"]:
        ratio, low, high = ratio_interval([row["ndcg"] for row in candidate],
                                          [row["ndcg"] for row in reference], resamples, seed)
        entry["ratio"] = ratio
        entry["interval"] = [bound if math.isfinite(bound) else None for bound in (low, high)]
    return entry, low


def compare(questions, candidate, reference, *, k, recall_k, threshold, min_quality, resamples, seed):
    """Per question class, keep the reference unless the candidate's lower bound reaches the threshold."""
    validate(questions)
    scored = [score_run(questions, run, k, recall_k) for run in (candidate, reference)]
    groups = defaultdict(list)
    for question in questions:
        groups[question["class"]].append(question["id"])

    def rows(ids):
        return [[scores[key] for key in ids] for scores in scored]

    classes = {}
    for name, ids in sorted(groups.items()):
        entry, low = contrast(*rows(ids), resamples, seed)
        chosen = low >= threshold and entry["candidate"]["ndcg"] >= min_quality
        classes[name] = {**entry, "decision": "candidate" if chosen else "reference"}
    overall, _ = contrast(*rows([question["id"] for question in questions]), resamples, seed)
    return {"k": k, "recall_k": recall_k, "threshold": threshold, "min_quality": min_quality,
            "resamples": resamples, "seed": seed, "classes": classes, "all": overall}


def load(path):
    return json.loads(Path(path).read_text(encoding="utf-8"))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("questions", help='JSON: {"questions": [{"id", "class", "text", "relevant": {passage: grade}}]}')
    parser.add_argument("--candidate", required=True, help='JSON run: {"system", "results": {question: [passages]}}')
    parser.add_argument("--reference", required=True, help="JSON run the candidate is compared with")
    parser.add_argument("--min-quality", type=float, required=True,
                        help="lowest mean nDCG a chosen candidate may have; declare it before running the test")
    parser.add_argument("--threshold", type=float, default=0.95, help="required lower bound of candidate/reference")
    parser.add_argument("--k", type=int, default=10, help="cutoff for nDCG and hit")
    parser.add_argument("--recall-k", type=int, default=50)
    parser.add_argument("--resamples", type=int, default=10000)
    parser.add_argument("--seed", type=int, default=0)
    args = parser.parse_args()
    candidate, reference = load(args.candidate), load(args.reference)
    report = compare(load(args.questions)["questions"], candidate["results"], reference["results"],
                     k=args.k, recall_k=args.recall_k, threshold=args.threshold, min_quality=args.min_quality,
                     resamples=args.resamples, seed=args.seed)
    print(json.dumps({"candidate": candidate["system"], "reference": reference["system"], **report},
                     indent=2, ensure_ascii=False, allow_nan=False))


if __name__ == "__main__":
    main()
