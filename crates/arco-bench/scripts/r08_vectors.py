#!/usr/bin/env python3
"""Build R08 retrieval runs from passage vectors with exact search, outside the product.

embed   passages.json questions.json --model NAME --out DIR   stores vectors with a local encoder
search  DIR                    C1: rank passages with the vector of each question
expand  DIR --seeds run.json   C5: rank passages with the mean vector of the first lexical seeds,
                               so no model runs at query time

For a public fixture, export the native lexical run used by expand with

    cargo run --locked --release -p arco-bench -- --r08-c0 passages.json questions.json --k 50 --timings c0-times.json > c0.json

C0 imports each passage as one document into an isolated temporary Fjall vault,
reopens its public snapshot, then ranks using the engine's hashed token cosine.
Optional timings cover import through flush/close, reopening and loading the index,
and one native ranking per question after a full warm-up pass.

passages.json is {"passages": [{"id", "text"}]}; questions.json is the file r08_evaluate.py reads.
search and expand print a run for r08_evaluate.py. Requires numpy; embed also requires
sentence-transformers.
"""
import argparse
import json
from pathlib import Path
import time

import numpy as np


def unit(vectors):
    return vectors / np.linalg.norm(vectors, axis=1, keepdims=True)


def rank(queries, passages, ids, k):
    """Top k passage ids per query by cosine similarity; equal scores are ordered by id."""
    scores = unit(queries) @ unit(passages).T
    by_id = np.argsort(np.argsort(np.array(ids)))
    return [[ids[i] for i in np.lexsort((by_id, -row))[:k]] for row in scores]


def seed_queries(seeds, ids, passages, seed_count):
    """One query per question: the mean direction of its first seeds. Also says which have seeds."""
    position = {passage: index for index, passage in enumerate(ids)}
    normalized = unit(passages)
    vectors = np.zeros((len(seeds), passages.shape[1]))
    for row, ranked in enumerate(seeds):
        unknown = [passage for passage in ranked[:seed_count] if passage not in position]
        if unknown:
            raise ValueError(f"unknown passage among the seeds: {unknown}")
        if ranked:
            mean = normalized[[position[passage] for passage in ranked[:seed_count]]].mean(axis=0)
            vectors[row] = mean / np.linalg.norm(mean)
    return vectors, np.array([bool(ranked) for ranked in seeds])


def expand(seed_results, questions, ids, passages, seed_count, k):
    seeds = [seed_results.get(question, []) for question in questions]
    vectors, answered = seed_queries(seeds, ids, passages, seed_count)
    results = {question: [] for question in questions}
    seeded = [question for question, has_seeds in zip(questions, answered) if has_seeds]
    if seeded:
        results.update(zip(seeded, rank(vectors[answered], passages, ids, k)))
    return results


def embed(args):
    from sentence_transformers import SentenceTransformer

    passages = json.loads(Path(args.passages).read_text(encoding="utf-8"))["passages"]
    questions = json.loads(Path(args.questions).read_text(encoding="utf-8"))["questions"]
    model = SentenceTransformer(args.model, device="cpu")
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    np.save(out / "passages.npy", model.encode(
        [row["text"] for row in passages], prompt=args.passage_prompt, normalize_embeddings=True))
    vectors, encode_ms = [], {}
    for question in questions:
        start = time.perf_counter_ns()
        vectors.append(model.encode(question["text"], prompt=args.query_prompt, normalize_embeddings=True))
        encode_ms[question["id"]] = round((time.perf_counter_ns() - start) / 1e6, 3)
    np.save(out / "questions.npy", np.stack(vectors))
    index = {"model": args.model, "query_prompt": args.query_prompt, "passage_prompt": args.passage_prompt,
             "dimension": int(vectors[0].shape[0]), "passages": [row["id"] for row in passages],
             "questions": [question["id"] for question in questions], "question_encode_ms": encode_ms}
    (out / "index.json").write_text(json.dumps(index, indent=2, ensure_ascii=False), encoding="utf-8")
    print(json.dumps({key: index[key] for key in ("model", "dimension")} |
                     {"passages": len(passages), "questions": len(questions)}))


def stored(directory):
    root = Path(directory)
    index = json.loads((root / "index.json").read_text(encoding="utf-8"))
    return index, np.load(root / "passages.npy"), np.load(root / "questions.npy")


def search(args):
    index, passages, questions = stored(args.vectors)
    results = dict(zip(index["questions"], rank(questions, passages, index["passages"], args.k)))
    print(json.dumps({"system": f"C1:{index['model']}", "results": results}, ensure_ascii=False))


def expand_command(args):
    index, passages, _ = stored(args.vectors)
    seeds = json.loads(Path(args.seeds).read_text(encoding="utf-8"))["results"]
    results = expand(seeds, index["questions"], index["passages"], passages, args.seed_count, args.k)
    print(json.dumps({"system": f"C5:{index['model']}:seeds={args.seed_count}", "results": results},
                     ensure_ascii=False))


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    step = commands.add_parser("embed")
    step.add_argument("passages")
    step.add_argument("questions")
    step.add_argument("--model", required=True)
    step.add_argument("--out", required=True)
    step.add_argument("--query-prompt", help="text the model expects before a question, if any")
    step.add_argument("--passage-prompt", help="text the model expects before a passage, if any")
    step.set_defaults(run=embed)
    step = commands.add_parser("search")
    step.add_argument("vectors")
    step.add_argument("--k", type=int, default=50)
    step.set_defaults(run=search)
    step = commands.add_parser("expand")
    step.add_argument("vectors")
    step.add_argument("--seeds", required=True, help="lexical run whose first passages seed each question")
    step.add_argument("--seed-count", type=int, required=True, help="fix it before running the test")
    step.add_argument("--k", type=int, default=50)
    step.set_defaults(run=expand_command)
    args = parser.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()
