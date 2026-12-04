"""Replay the frozen public EUR-Lex C1 bank through arco-graphd over MCP stdio.

python3 r08_knowledge_eurlex.py /path/to/arco-graphd --python /venv/bin/python --model /local/e5-base
Writes JSON to stdout. Only the disposable Fjall vault is modified.
"""
import argparse
from collections import defaultdict
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import platform
import statistics
import subprocess
import tempfile
from time import perf_counter_ns

from r08_evaluate import score_run, validate
from review_service import Server, configuration, require, summarize


ROOT = Path(__file__).resolve().parents[3]
BANK = ROOT / "crates/arco-bench/fixtures/r08-recupero-eurlex"
REFERENCE = ROOT / "docs/misure-r08-recupero-eurlex/base-c1.json"


def load(path):
    return json.loads(path.read_text(encoding="utf-8"))


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def import_passages(writer, passages):
    documents = {}
    for key, text in passages.items():
        location = {"Lines": {"first": 1, "last": len(text.splitlines())}}
        document = {"key": key, "title": key, "original": list(text.encode("utf-8")),
                    "segments": [{"location": location, "text": text}],
                    "claims": [], "ring": "Public", "scope": 0}
        result = writer.call("corpus_import", document=document)
        require(result["written"] and result["claims"] == 0, f"import {key}")
        documents[key] = (result["document"], result["revision"], location)
    return documents


def query(reader, question, passages, documents, k):
    start = perf_counter_ns()
    response = reader.call("corpus_knowledge_path", limit=k, query=question["text"])
    elapsed_ms = (perf_counter_ns() - start) / 1e6
    hits = response["hits"]
    keys = [hit["key"] for hit in hits]
    require(len(keys) == len(set(keys)) == k, f"unique top-{k} for {question['id']}")
    for hit in hits:
        key = hit["key"]
        uid, revision, location = documents[key]
        require(hit["paths"] == [], f"unexpected path for {key}")
        require(hit["excerpt"] == passages[key] and hit["location"] == location
                and hit["document"] == uid and hit["revision"] == revision
                and hit["branch"] == 0 and hit["segment"] == 0, f"citation differs for {key}")
    return keys, round(elapsed_ms, 4)


def quality(questions, ranked, reference, k):
    actual = score_run(questions, ranked, k)
    expected = score_run(questions, reference, k)
    groups = {"all": [row["id"] for row in questions]}
    for row in questions:
        groups.setdefault(row["class"], []).append(row["id"])
    report = {}
    for group, ids in groups.items():
        def summarize_scores(scores):
            return {"ndcg_at_10": statistics.mean(scores[key]["ndcg"] for key in ids),
                    "hit_at_10": statistics.mean(scores[key]["hit"] for key in ids),
                    "questions_with_hit": sum(int(scores[key]["hit"]) for key in ids)}
        report[group] = {
            "questions": len(ids), "service": summarize_scores(actual),
            "reference": summarize_scores(expected),
            "order_mismatch_ids": [key for key in ids if ranked[key] != reference[key][:k]],
            "membership_mismatch_ids": [
                key for key in ids if set(ranked[key]) != set(reference[key][:k])
            ],
        }
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--python", type=Path, required=True, help="local model interpreter")
    parser.add_argument("--model", type=Path, required=True, help="frozen local E5-base checkpoint")
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    python = args.python.absolute()  # A venv interpreter can be a symlink.
    model = args.model.resolve(strict=True)
    protocol = load(BANK / "protocol.json")
    checkpoint = protocol["models"]["base"]
    require(all(sha256(model / name) == digest for name, digest in checkpoint["files_sha256"].items()),
            "frozen E5-base checkpoint file hashes")
    for name in ("questions", "passages"):
        require(sha256(BANK / f"{name}.json") == protocol[f"{name}_sha256"], f"frozen {name}")
    passages = {p["id"]: p["text"] for p in load(BANK / "passages.json")["passages"]}
    questions = load(BANK / "questions.json")["questions"]
    validate(questions)
    reference = load(REFERENCE)["results"]
    require(len(passages) == protocol["passages"] and len(questions) == protocol["questions"]
            and set(reference) == {q["id"] for q in questions}, "frozen bank dimensions")
    k = protocol["ndcg_and_hit_k"]
    repeats = protocol["warm_repetitions_for_vector_latencies"]
    ranks, times = {}, defaultdict(list)
    with tempfile.TemporaryDirectory(prefix="arco-eurlex-knowledge-") as directory:
        config = configuration(directory)
        settings = load(config)
        settings["vaults"]["v"]["semantic"] = {"python": str(python), "model": str(model)}
        config.write_text(json.dumps(settings), encoding="utf-8")
        with Server(binary, config) as writer:
            start = perf_counter_ns()
            documents = import_passages(writer, passages)
            import_ms = round((perf_counter_ns() - start) / 1e6, 4)
        with Server(binary, config, "reader") as reader:
            first = questions[0]
            cold_rank, cold_ms = query(reader, first, passages, documents, k)
            for _ in range(repeats):
                for question in questions:
                    key = question["id"]
                    rank, warm_ms = query(reader, question, passages, documents, k)
                    require(rank == ranks.setdefault(key, rank), f"repeatable ranking {key}")
                    times[key].append(warm_ms)
            require(cold_rank == ranks[first["id"]], "same cold and warm ranking")

    groups = defaultdict(list)
    for row in questions:
        groups["all"].extend(times[row["id"]])
        groups[row["class"]].extend(times[row["id"]])
    versions = subprocess.check_output([
        python, "-I", "-c",
        "import json,platform; from importlib.metadata import version; "
        "print(json.dumps({'python':platform.python_version(), **{p:version(p) for p in "
        "('torch','sentence-transformers','transformers','numpy')}}))"
    ], text=True)
    print(json.dumps({
        "system": "arco-graphd corpus_knowledge_path, C1 E5-base, MCP stdio",
        "utc": datetime.now(timezone.utc).isoformat(), "platform": platform.platform(),
        "versions": json.loads(versions), "binary_sha256": sha256(binary),
        "model": checkpoint, "reference_sha256": sha256(REFERENCE),
        "passages_sha256": protocol["passages_sha256"], "questions_sha256": protocol["questions_sha256"],
        "fixture": {"passages": len(passages), "articles": protocol["articles"], "claims": 0,
                    "scope": 0, "ring": "Public", "branch": 0, "durability": "buffer",
                    "expected_paths_per_hit": 0, "verbatim_segment_per_document": True},
        "timing_scope": "MCP client through parsed reply, one reader. Cold is the first call in a "
                        "fresh server (vault opening, worker, model and embeddings); OS caches unmanaged. "
                        "Warm uses the same server and unchanged visible documents, four passes in "
                        "frozen question order. Import measured separately.",
        "import_ms": import_ms, "cold": {"question": first["id"], "ms": cold_ms},
        "warm": summarize(groups), "warm_ms_by_question": times,
        "top_k": k, "quality": quality(questions, ranks, reference, k),
        "results": ranks,
    }, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
