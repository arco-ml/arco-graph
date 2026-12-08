#!/usr/bin/env python3
"""Offline IT→EN pilot. Requires numpy, torch, transformers and local E5-small weights.

python3 eurlex_search.py ARTICLES.json QUERIES.json ARCO_GRAPHD MODEL_DIR OUTPUT.json
Use intfloat/multilingual-e5-small at 614241f622f53c4eeff9890bdc4f31cfecc418b3
(config.json, model.safetensors, tokenizer.json, tokenizer_config.json, special_tokens_map.json).
Acquire the five files once from https://huggingface.co/intfloat/multilingual-e5-small/resolve/
followed by the revision and the filename. The benchmark verifies SHA-256 before offline loading.
"""
import argparse
import hashlib
import json
import math
import os
import platform
import random
import re
import statistics
import sys
import tempfile
import time
from pathlib import Path

os.environ.setdefault("TOKENIZERS_PARALLELISM", "false")

import numpy as np
import torch
import transformers
from transformers import AutoModel, AutoTokenizer

sys.dont_write_bytecode = True
from review_service import Server, configuration


MODEL_ID = "intfloat/multilingual-e5-small"
MODEL_REVISION = "614241f622f53c4eeff9890bdc4f31cfecc418b3"
EXPECTED_MODEL_SHA256 = {
    "config.json": "69137736cab8b8903a07fe8afaafdda25aac55415a12a55d1bffa9f581abf959",
    "model.safetensors": "1a55775f53449dac10a2bcbc312469fac40b96d53198c407081a831f81c98477",
    "tokenizer.json": "0b44a9d7b51c3c62626640cda0e2c2f70fdacdc25bbbd68038369d14ebdf4c39",
    "tokenizer_config.json": "a1d6bc8734a6f635dc158508bef000f8e2e5a759c7d92f984b2c86e5ff53425b",
    "special_tokens_map.json": "d05497f1da52c5e09554c0cd874037a083e1dc1b9cfd48034d1c717f1afc07a7",
}
WORDS_PER_LINE, WINDOW_LINES, OVERLAP_LINES = 24, 6, 1
SEEDS, FUSION_DEPTH, RRF_K = 3, 50, 60
REPEATS = 3


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def passages_and_documents(articles):
    """Coordinates refer to our normalized 24-word lines, identical for both backends."""
    texts, owners, lookup, documents = [], [], {}, []
    for article in articles:
        owner = f"{article['act']}/{article['article']}"
        words = article["text"].split()
        lines = [" ".join(words[i:i + WORDS_PER_LINE]) for i in range(0, len(words), WORDS_PER_LINE)]
        if not lines or not article["title"]:
            raise ValueError(f"missing content in {owner}")
        segments = []
        for start in range(0, len(lines), WINDOW_LINES - OVERLAP_LINES):
            end = min(len(lines), start + WINDOW_LINES)
            body = "\n".join(lines[start:end])
            passage = article["title"] + "\n" + body
            lookup[(owner, start + 1)] = len(texts)
            texts.append(passage)
            owners.append(owner)
            # Arco prepends the document title to the first indexed segment.
            segments.append({"location": {"Lines": {"first": start + 1, "last": end}},
                             "text": passage if start else body})
            if end == len(lines):
                break
        documents.append({"key": owner, "title": article["title"], "ring": "Public",
                          "scope": 0, "original": list("\n".join(lines).encode()),
                          "segments": segments, "claims": []})
    return texts, owners, lookup, documents


class Encoder:
    def __init__(self, path):
        self.tokenizer = AutoTokenizer.from_pretrained(path, local_files_only=True)
        self.model = AutoModel.from_pretrained(path, local_files_only=True,
                                               use_safetensors=True).to("cpu").eval()
        self.max_tokens = 0

    @torch.inference_mode()
    def encode(self, texts, prefix):
        batches = []
        for pos in range(0, len(texts), 12):
            inputs = self.tokenizer([prefix + text for text in texts[pos:pos + 12]],
                                    padding=True, truncation=False, return_tensors="pt",
                                    verbose=False)
            length = inputs["input_ids"].shape[1]
            self.max_tokens = max(self.max_tokens, length)
            if length > 512:
                raise ValueError(f"overlong encoder input ({length} tokens)")
            hidden = self.model(**inputs).last_hidden_state
            mask = inputs["attention_mask"].unsqueeze(-1)
            pooled = (hidden * mask).sum(1) / mask.sum(1)
            batches.append(torch.nn.functional.normalize(pooled, p=2, dim=1).numpy())
        return np.vstack(batches)


def unique_articles(passages, owners):
    return list(dict.fromkeys(owners[i] for i in passages))


def fuse(lexical, semantic):
    weights = {}
    for ranking in (lexical, semantic):
        for i, article in enumerate(ranking[:FUSION_DEPTH], start=1):
            weights[article] = weights.get(article, 0.0) + 1 / (RRF_K + i)
    return sorted(weights, key=lambda a: (-weights[a], a))


def query_method(method, question, reader, encoder, embeddings, owners, lookup):
    hits = reader.call("corpus_similar", query=question, limit=200)["hits"]
    passages = [lookup[(hit["key"], hit["location"]["Lines"]["first"])] for hit in hits]
    lexical = unique_articles(passages, owners)
    seeds = passages[:SEEDS]
    if method == "C0" or (method == "C5" and not seeds):
        return lexical, seeds, []
    if method == "C1":
        vector = encoder.encode([question], "query: ")[0]
    else:
        centroid = embeddings[seeds].mean(axis=0)
        norm = np.linalg.norm(centroid)
        if norm == 0:
            return lexical, seeds, []
        vector = centroid / norm
    scores = np.einsum("ij,j->i", embeddings, vector)
    semantic = unique_articles(np.argsort(-scores, kind="stable"), owners)
    return fuse(lexical, semantic), seeds, semantic


def literal_words(text):
    return set(re.findall(r"[^\W_]+", text.casefold()))


def rank_of(ranking, target):
    return 1 + ranking.index(target) if target in ranking else None


def gain(rank):
    return 1 / math.log2(rank + 1) if rank is not None and rank <= 10 else 0


def summarize(trials):
    group = {"queries": len(trials)}
    for method in ("C0", "C1", "C5"):
        ranks = [t[method]["rank"] for t in trials]
        samples = sorted(ms for t in trials for ms in t[method]["ms"])
        group[method] = {"ndcg_at_10": statistics.mean(map(gain, ranks)),
                         "expected_in_top10": sum(r is not None and r <= 10 for r in ranks),
                         "recall_at_50": statistics.mean(r is not None and r <= 50 for r in ranks),
                         "p95_ms": samples[math.ceil(0.95 * len(samples)) - 1],
                         "latency_samples": len(samples)}
    group["queries_with_relevant_article_in_seeds"] = sum(t["target"] in t["seeds"] for t in trials)
    group["queries_with_no_seeds"] = sum(not t["seeds"] for t in trials)
    group["queries_with_seeds_but_no_literal_overlap"] = sum(
        bool(t["seeds"]) and not t["seed_literal_overlap"] for t in trials)
    ranks = [t["query_vector_only_rank"] for t in trials]
    group["query_vector_only_diagnostic"] = {
        "ndcg_at_10": statistics.mean(map(gain, ranks)), "expected_in_top10": sum(r <= 10 for r in ranks),
        "recall_at_50": statistics.mean(r <= 50 for r in ranks)}
    # One sample unit per question. Ratios with zero denominator are undefined.
    rng = random.Random(20261203)
    pairs = [(gain(t["C1"]["rank"]), gain(t["C5"]["rank"])) for t in trials]
    ratios = []
    for _ in range(2000):
        resample = rng.choices(pairs, k=len(pairs))
        c1, c5 = map(sum, zip(*resample))
        if c1:
            ratios.append(c5 / c1)
    group["paired_bootstrap_c5_over_c1"] = {
        "valid_draws": len(ratios),
        "interval95": np.quantile(ratios, [0.025, 0.975]).tolist() if ratios else None}
    return group


def evaluate(questions, texts, reader, encoder, embeddings, owners, lookup):
    methods = ["C0", "C1", "C5"]
    for method in methods:
        query_method(method, "Chi può consultare una richiesta?", reader, encoder,
                     embeddings, owners, lookup)
    results = []
    for i, q in enumerate(questions):
        target = f"{q['act']}/{q['article']}"
        entry = {"id": q["id"], "target": target}
        for rep in range(REPEATS):
            offset = (i + rep) % len(methods)
            for method in methods[offset:] + methods[:offset]:
                start = time.perf_counter_ns()
                ranking, seeds, semantic = query_method(method, q["query"], reader, encoder,
                                                       embeddings, owners, lookup)
                elapsed = (time.perf_counter_ns() - start) / 1e6
                rank = rank_of(ranking, target)
                if method not in entry:
                    entry[method] = {"rank": rank, "ms": [], "top3": ranking[:3]}
                if entry[method]["rank"] != rank:
                    raise ValueError("unstable ranking across repetitions")
                entry[method]["ms"].append(round(elapsed, 4))
                if method == "C1" and rep == 0:
                    entry["query_vector_only_rank"] = rank_of(semantic, target)
                if method == "C5" and rep == 0:
                    entry["seeds"] = [owners[j] for j in seeds]
                    seed_words = set().union(*(literal_words(texts[j]) for j in seeds))
                    entry["seed_literal_overlap"] = sorted(literal_words(q["query"]) & seed_words)
        results.append(entry)
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("articles", "queries", "binary", "model_dir", "output"):
        parser.add_argument(name, type=Path)
    p = parser.parse_args()
    model_sha = {name: digest(p.model_dir / name) for name in EXPECTED_MODEL_SHA256}
    if model_sha != EXPECTED_MODEL_SHA256:
        raise ValueError(f"model files differ from {MODEL_ID}@{MODEL_REVISION}")
    torch.set_num_threads(4)
    raw = json.loads(p.articles.read_text(encoding="utf-8"))
    articles = sorted((a for a in raw if a["lang"] == "en"), key=lambda a: (a["act"], a["article"]))
    questions = json.loads(p.queries.read_text(encoding="utf-8"))
    keys = {(a["act"], a["article"]) for a in articles}
    if len(keys) != len(articles) or not questions or len({q["id"] for q in questions}) != len(questions):
        raise ValueError("duplicate articles or invalid queries")
    if any((q["act"], q["article"]) not in keys for q in questions):
        raise ValueError("query points outside the English corpus")
    texts, owners, lookup, documents = passages_and_documents(articles)
    start = time.perf_counter()
    encoder = Encoder(p.model_dir)
    embeddings = encoder.encode(texts, "passage: ")
    indexing_s = time.perf_counter() - start
    max_passage_tokens = encoder.max_tokens
    with tempfile.TemporaryDirectory(prefix="arco-eurlex-search-") as directory:
        config = configuration(directory)
        with Server(p.binary.resolve(), config) as writer:
            for document in documents:
                if not writer.call("corpus_import", document=document)["written"]:
                    raise ValueError(f"article not indexed: {document['key']}")
        with Server(p.binary.resolve(), config, "reader") as reader:
            trials = evaluate(questions, texts, reader, encoder, embeddings, owners, lookup)
    groups = {"all": summarize(trials)}
    for act in sorted({q["act"] for q in questions}):
        groups[act] = summarize([t for t in trials if t["target"].startswith(act + "/")])
    result = {
        "model_reference": f"{MODEL_ID}@{MODEL_REVISION}",
        "model_files_sha256": model_sha,
        "python": platform.python_version(), "platform": platform.platform(),
        "numpy": np.__version__, "torch": torch.__version__, "transformers": transformers.__version__,
        "cpu_threads": torch.get_num_threads(), "inference": "local CPU, FP32, mean pool, L2",
        "input_sha256": {"articles": digest(p.articles), "queries": digest(p.queries),
                         "arco_graphd": digest(p.binary), "script": digest(Path(__file__))},
        "articles_en": len(articles), "passages": len(texts), "embedding_dimensions": embeddings.shape[1],
        "max_passage_tokens_with_prefix": max_passage_tokens, "truncated_passages": 0,
        "model_load_and_passage_encoding_s": round(indexing_s, 2),
        "window_words": WORDS_PER_LINE * WINDOW_LINES, "overlap_words": WORDS_PER_LINE * OVERLAP_LINES,
        "lexical_backend": "arco-graphd corpus_similar over English segments, top 200, deduplicate by article",
        "dense_backend": "exact cosine on all passages, best passage per article",
        "fusion": f"article reciprocal rank fusion, equal weights, k={RRF_K}, depth={FUSION_DEPTH} per list",
        "c1": "lexical + encoded Italian question", "c5": f"lexical + mean of top {SEEDS} lexical passage vectors",
        "latency": "warm independent end-to-end search, includes lexical MCP stdio/JSON, encoder for C1, ranking; excludes offline indexing",
        "repetitions": REPEATS, "groups": groups, "trials": trials}
    p.output.write_text(json.dumps(result, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(json.dumps(groups, indent=2))


if __name__ == "__main__":
    main()
