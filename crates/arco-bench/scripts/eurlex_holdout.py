#!/usr/bin/env python3
"""Measure four IT→EN retrieval paths on the EUR-Lex article holdout.

Usage: python3 -B eurlex_holdout.py ARTICLES BINARY E5_SMALL_DIR E5_BASE_DIR OUTPUT
Fixtures in ../fixtures pin both the held-out judgements and the second encoder.
"""
import argparse
from collections import Counter, defaultdict
import gc
import json
import math
import platform
import random
import statistics
import sys
import tempfile
import time
from pathlib import Path

sys.dont_write_bytecode = True
import eurlex_search as pilot
from review_service import Server, configuration

np = pilot.np
FIXTURES = Path(__file__).resolve().parents[1] / "fixtures"
METHODS = ("lexical", "vector", "rrf", "conditional")
REPEATS = len(METHODS)
BOOTSTRAP_SEED = 20261203
BOOTSTRAP_DRAWS = 5000


def load(path):
    return json.loads(path.read_text(encoding="utf-8"))


def validate(articles, questions, old_questions):
    targets = {(q["act"], q["article"]) for q in questions}
    ids = {q["id"] for q in questions}
    queries = {q["query"].strip().casefold() for q in questions}
    counts = Counter((q["act"], q["class"]) for q in questions)
    expected = {(act, cls): 8 for act in ("gdpr", "ai-act") for cls in ("ordinaria", "termine")}
    if counts != expected or any(len(x) != 32 for x in (targets, ids, queries)) or "" in queries:
        raise ValueError("the holdout must have 32 distinct targets, IDs and questions in four strata")
    if targets & {(q["act"], q["article"]) for q in old_questions} or queries & {
            q["query"].strip().casefold() for q in old_questions}:
        raise ValueError("holdout overlaps the pilot")
    indexed = {(a["act"], a["article"]) for a in articles}
    if not targets <= indexed or len(indexed) != len(articles) or len(indexed) != 212:
        raise ValueError("incorrect English article set")


def rare_passage_tokens(articles, texts):
    frequencies = Counter()
    for article in articles:
        frequencies.update(pilot.literal_words(article["title"] + "\n" + article["text"]))
    rare = {token for token, count in frequencies.items()
            if len(token) >= 3 and 20 * count <= len(articles)}
    return [rare & pilot.literal_words(text) for text in texts]


def vector_ranking(question, encoder, embeddings, owners):
    vector = encoder.encode([question], "query: ")[0]
    scores = np.einsum("ij,j->i", embeddings, vector)
    return pilot.unique_articles(np.argsort(-scores, kind="stable"), owners)


def query(method, question, reader, encoder, embeddings, owners, lookup, rare):
    if method == "vector":
        return vector_ranking(question, encoder, embeddings, owners), []
    hits = reader.call("corpus_similar", query=question, limit=200)["hits"]
    passages = [lookup[(hit["key"], hit["location"]["Lines"]["first"])] for hit in hits]
    lexical = pilot.unique_articles(passages, owners)
    if method == "lexical":
        return lexical, []
    semantic = vector_ranking(question, encoder, embeddings, owners)
    if method == "rrf":
        return pilot.fuse(lexical, semantic), []
    query_words = pilot.literal_words(question)
    matches = sorted(set().union(*(rare[i] & query_words for i in passages[:3])))
    return (pilot.fuse(lexical, semantic) if matches else semantic), matches


def evaluate(questions, reader, encoder, embeddings, owners, lookup, rare):
    args = (reader, encoder, embeddings, owners, lookup, rare)
    for method in METHODS:
        query(method, "Chi può consultare una richiesta?", *args)
    trials = []
    for i, q in enumerate(questions):
        target = f"{q['act']}/{q['article']}"
        entry = {"id": q["id"], "act": q["act"], "class": q["class"], "target": target}
        for rep in range(REPEATS):
            offset = (i + rep) % len(METHODS)
            for method in METHODS[offset:] + METHODS[:offset]:
                start = time.perf_counter_ns()
                ranked, matches = query(method, q["query"], *args)
                elapsed = (time.perf_counter_ns() - start) / 1e6
                rank = pilot.rank_of(ranked, target)
                if rep == 0:
                    entry[method] = {"rank": rank, "ms": []}
                    if method == "conditional":
                        entry["matched_rare_tokens"] = matches
                elif rank != entry[method]["rank"]:
                    raise ValueError(f"unstable ranking for {q['id']} / {method}")
                if method == "conditional" and matches != entry["matched_rare_tokens"]:
                    raise ValueError("unstable lexical signal")
                entry[method]["ms"].append(round(elapsed, 4))
        expected_method = "rrf" if entry["matched_rare_tokens"] else "vector"
        if entry["conditional"]["rank"] != entry[expected_method]["rank"]:
            raise ValueError(f"conditional evaluation selected wrong ranking for {q['id']}")
        trials.append(entry)
    return trials


def summarize(trials):
    group = {"queries": len(trials), "activations": sum(bool(t["matched_rare_tokens"]) for t in trials)}
    for method in METHODS:
        ranks = [t[method]["rank"] for t in trials]
        times = sorted(ms for t in trials for ms in t[method]["ms"])
        in_top10 = sum(r is not None and r <= 10 for r in ranks)
        in_top50 = sum(r is not None and r <= 50 for r in ranks)
        group[method] = {
            "ndcg_at_10": statistics.mean(map(pilot.gain, ranks)),
            "expected_in_top10": in_top10, "recall_at_10": in_top10 / len(trials),
            "expected_in_top50": in_top50, "recall_at_50": in_top50 / len(trials),
            "p50_ms": statistics.median(times), "p95_ms": times[math.ceil(0.95 * len(times)) - 1],
            "latency_samples": len(times),
        }
    return group


def comparison(trials):
    strata = defaultdict(list)
    for t in trials:
        strata[t["act"], t["class"]].append(pilot.gain(t["conditional"]["rank"]) - pilot.gain(t["vector"]["rank"]))
    rng = random.Random(BOOTSTRAP_SEED)
    values = [strata[key] for key in sorted(strata)]
    deltas = [sum(sum(rng.choices(v, k=len(v))) for v in values) / len(trials)
              for _ in range(BOOTSTRAP_DRAWS)]
    return {"draws": BOOTSTRAP_DRAWS, "seed": BOOTSTRAP_SEED,
            "strata": ["act", "class"], "difference": sum(map(sum, values)) / len(trials),
            "percentile_interval95": np.quantile(deltas, [0.025, 0.975]).tolist()}


def model_run(name, spec, directory, questions, reader, texts, owners, lookup, rare):
    actual = {file: pilot.digest(directory / file) for file in spec["files_sha256"]}
    if actual != spec["files_sha256"]:
        raise ValueError(f"incorrect model files for {name}")
    start = time.perf_counter()
    encoder = pilot.Encoder(directory)
    embeddings = encoder.encode(texts, "passage: ")
    indexing = time.perf_counter() - start
    passage_tokens = encoder.max_tokens
    trials = evaluate(questions, reader, encoder, embeddings, owners, lookup, rare)
    groups = {"all": summarize(trials)}
    for field in ("act", "class"):
        for value in sorted({q[field] for q in questions}):
            groups[value] = summarize([t for t in trials if t[field] == value])
    return {"model_id": spec["model_id"], "revision": spec["revision"], "files_sha256": actual,
            "dimensions": embeddings.shape[1], "passage_encoding_and_model_load_s": round(indexing, 4),
            "max_passage_tokens": passage_tokens, "max_tokens_including_queries": encoder.max_tokens,
            "embedding_bytes": embeddings.nbytes, "groups": groups,
            "conditional_minus_vector_ndcg10": comparison(trials), "trials": trials}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("articles", "binary", "small_dir", "base_dir", "output"):
        parser.add_argument(name, type=Path)
    p = parser.parse_args()
    pilot.torch.set_num_threads(4)
    qfile = FIXTURES / "eurlex-holdout-it.json"
    previous = FIXTURES / "eurlex-queries-it.json"
    second = FIXTURES / "eurlex-second-encoder.json"
    questions = load(qfile)
    articles = sorted((a for a in load(p.articles) if a["lang"] == "en"), key=lambda a: (a["act"], a["article"]))
    validate(articles, questions, load(previous))
    texts, owners, lookup, documents = pilot.passages_and_documents(articles)
    if len(texts) != 689:
        raise ValueError("holdout requires the same 689 passages as the pilot")
    rare = rare_passage_tokens(articles, texts)
    small = {"model_id": pilot.MODEL_ID, "revision": pilot.MODEL_REVISION, "files_sha256": pilot.EXPECTED_MODEL_SHA256}
    models = {}
    with tempfile.TemporaryDirectory(prefix="arco-eurlex-holdout-") as directory:
        config = configuration(directory)
        with Server(p.binary.resolve(), config) as writer:
            for doc in documents:
                if not writer.call("corpus_import", document=doc)["written"]:
                    raise ValueError(f"failed to write {doc['key']}")
        with Server(p.binary.resolve(), config, "reader") as reader:
            for name, spec, path in (("small", small, p.small_dir), ("base", load(second), p.base_dir)):
                models[name] = model_run(name, spec, path, questions, reader, texts, owners, lookup, rare)
                gc.collect()
    for left, right in zip(models["small"]["trials"], models["base"]["trials"]):
        if left["matched_rare_tokens"] != right["matched_rare_tokens"] or left["lexical"]["rank"] != right["lexical"]["rank"]:
            raise ValueError("lexical evidence changed between encoders")
    result = {
        "runtime": {"platform": platform.platform(), "python": platform.python_version(),
                    "torch": pilot.torch.__version__, "numpy": np.__version__, "transformers": pilot.transformers.__version__,
                    "cpu_threads": pilot.torch.get_num_threads()},
        "inputs_sha256": {name: pilot.digest(path) for name, path in (
            ("articles", p.articles), ("holdout", qfile), ("pilot_questions", previous),
            ("second_model_manifest", second), ("arco_graphd", p.binary), ("script", Path(__file__)),
            ("pilot_helpers", Path(pilot.__file__)))},
        "english_articles": len(articles), "passages": len(texts), "repetitions": REPEATS,
        "rrf": {"k": pilot.RRF_K, "depth": pilot.FUSION_DEPTH}, "lexical_passage_limit": 200,
        "gate": {"seed_passages": 3, "minimum_token_length": 3, "max_article_fraction": 0.05},
        "model_order": list(models), "models": models,
    }
    p.output.write_text(json.dumps(result, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(f"{len(questions)} questions, {len(texts)} passages, {len(models)} encoders: {p.output}")


if __name__ == "__main__":
    main()
