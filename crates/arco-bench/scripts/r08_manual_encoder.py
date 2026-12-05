"""Measure E5 maintenance over MCP on public manuals, with a POSIX-only lab probe.

python3 r08_manual_encoder.py /path/to/arco-graphd /path/to/manuals --python /venv/bin/python --model /local/e5-base
The default run also reads after each of 20 arrivals in a second disposable vault.
Pass --batch-20-queries-only for a separate equal-request-count comparison after the batch.
Pass --require-incremental to verify every encoded passage against the new distinct input texts.
On reopen this cross-version probe accepts a full RAM rebuild or complete disk reuse.
Use r08_persistent_reopen.py --expect persistent to require disk reuse.
"""
import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import platform
import shlex
import sys
import tempfile
from time import perf_counter_ns


ROOT = Path(__file__).resolve().parents[3]
FIXTURE = ROOT / "crates/arco-bench/fixtures/r08-incremental-manuals/manifest.json"
MODEL_BANK = ROOT / "crates/arco-bench/fixtures/r08-recupero-eurlex/protocol.json"
QUESTION = "Come posso visualizzare le informazioni di un file?"
WARM_READS = 8


def digest(text):
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def elapsed(start):
    return round((perf_counter_ns() - start) / 1e6, 4)


def observe_worker(log, flags):
    # The graphd executable supplies the embedded worker verbatim as the -c argument.
    if flags[:3] != ["-I", "-u", "-c"] or len(flags) != 5:
        raise ValueError("unexpected worker invocation")
    _, _, _, source, model = flags
    import resource
    from importlib.metadata import version

    def peak_mib():
        scale = 1024 ** 2 if sys.platform == "darwin" else 1024
        return round(resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / scale, 2)

    def emit(**fields):
        with log.open("a", encoding="utf-8") as out:
            print(json.dumps(fields, separators=(",", ":")), file=out)
    emit(kind="worker", source_sha256=digest(source))
    from sentence_transformers import SentenceTransformer

    load_model = SentenceTransformer.__init__
    encode = SentenceTransformer.encode

    def counted_init(self, *args, **kwargs):
        start = perf_counter_ns()
        load_model(self, *args, **kwargs)
        emit(kind="model_load", ms=elapsed(start), max_tokens=self.max_seq_length, peak_mib=peak_mib(),
             versions={name: version(name) for name in ("sentence-transformers", "torch", "transformers", "numpy")})

    def counted_encode(self, sentences, *args, **kwargs):
        start = perf_counter_ns()
        result = encode(self, sentences, *args, **kwargs)
        ms = elapsed(start)
        entries = [sentences] if isinstance(sentences, str) else sentences
        before_probe = perf_counter_ns()
        role = {"query: ": "query", "passage: ": "passages"}[kwargs["prompt"]]
        data = [text.encode("utf-8") for text in entries]
        hashes = [hashlib.sha256(text).hexdigest() for text in data]
        emit(kind=role, ms=ms, bytes=sum(map(len, data)), hashes=hashes,
             peak_mib=peak_mib(), hash_ms=elapsed(before_probe))
        return result

    SentenceTransformer.__init__ = counted_init
    SentenceTransformer.encode = counted_encode
    sys.argv = ["-c", model]
    exec(compile(source, "<arco-graphd worker>", "exec"), {"__name__": "__main__"})


class Probe:
    def __init__(self, directory, python, require_incremental):
        self.require_incremental = require_incremental
        self.log = directory / "encode.jsonl"
        self.log.touch()
        self.offset = 0
        self.executable = directory / "python-with-probe"
        args = [str(python), "-I", "-u", str(Path(__file__).resolve()), "--probe", str(self.log)]
        self.executable.write_text('#!/bin/sh\nexec ' + shlex.join(args) + ' "$@"\n', encoding="utf-8")
        self.executable.chmod(0o700)

    def drain(self):
        with self.log.open("r", encoding="utf-8") as stream:
            stream.seek(self.offset)
            events = [json.loads(line) for line in stream]
            self.offset = stream.tell()
        return events


def bank(documents):
    return Counter(digest(segment["text"]) for doc in documents.values()
                   for segment in doc["segments"] if segment["text"].strip())


def observations(events, previous, current, expected=None):
    encoded = Counter(h for e in events if e["kind"] == "passages" for h in e["hashes"])
    if encoded.keys() - current.keys():
        raise ValueError("encoder observed a passage outside the current input set")
    if expected is not None and encoded != Counter(expected):
        raise ValueError(f"expected one encoding for each of {len(expected)} distinct "
                         f"passage texts, observed {encoded.total()} encodings of {len(encoded)} texts")
    # Match occurrences. Many real manuals share identical lines and headings.
    unchanged = previous & current
    questions = [h for e in events if e["kind"] == "query" for h in e["hashes"]]
    if set(questions) - {digest(QUESTION)}:
        raise ValueError("unexpected probe query digest")
    return {
        "worker_source_sha256": [e["source_sha256"] for e in events if e["kind"] == "worker"],
        "model_load_ms": [e["ms"] for e in events if e["kind"] == "model_load"],
        "model_max_tokens": [e["max_tokens"] for e in events if e["kind"] == "model_load"],
        "model_versions": [e["versions"] for e in events if e["kind"] == "model_load"],
        "worker_process_peak_rss_mib": max((e["peak_mib"] for e in events if "peak_mib" in e), default=None),
        "probe_hash_inputs_ms": round(sum(e.get("hash_ms", 0) for e in events), 4),
        "passage_encode_calls": sum(e["kind"] == "passages" for e in events),
        "passages_encoded": encoded.total(),
        "encoded_passage_utf8_bytes": sum(e["bytes"] for e in events if e["kind"] == "passages"),
        "encoded_matching_unchanged_occurrences": (encoded & unchanged).total(),
        "passage_encode_ms": round(sum(e["ms"] for e in events if e["kind"] == "passages"), 4),
        "questions_encoded": len(questions),
        "query_encode_ms": round(sum(e["ms"] for e in events if e["kind"] == "query"), 4),
    }


def phase(client, probe, documents, inputs, written, warm_reads, reopened=False):
    from review_service import require, summarize
    previous = bank(documents)
    start = perf_counter_ns()
    receipts = [client.call("corpus_import", document=doc) for doc in inputs]
    import_ms = elapsed(start)
    require(sum(r["written"] for r in receipts) == written, "expected number of new revisions")
    documents.update((doc["key"], doc) for doc in inputs)
    current = bank(documents)
    idle = () if probe.require_incremental else None
    writes = observations(probe.drain(), previous, current, idle)
    start = perf_counter_ns()
    reply = client.call("corpus_knowledge_path", query=QUESTION, limit=3)
    first_ms = elapsed(start)
    require(bool(reply["hits"]), "ranked visible manuals")
    fresh_worker = not previous or reopened
    expected = current.keys() if fresh_worker else current.keys() - previous.keys()
    events = probe.drain()
    if reopened and not any(event["kind"] == "passages" for event in events):
        expected = ()
    first = observations(events, previous, current, expected if probe.require_incremental else None)
    warm_ms = []
    for _ in range(warm_reads):
        start = perf_counter_ns()
        other = client.call("corpus_knowledge_path", query=QUESTION, limit=3)
        warm_ms.append(elapsed(start))
        require(other == reply, "repeatable warm response")
    warm = observations(probe.drain(), current, current, idle)
    require(first["questions_encoded"] == 1 and warm["questions_encoded"] == warm_reads,
            "probe observed every query")
    if probe.require_incremental:
        require(writes["questions_encoded"] == 0 and not writes["model_load_ms"]
                and len(first["model_load_ms"]) == int(fresh_worker) and not warm["model_load_ms"],
                "model loaded exactly once on first use of each worker")
    return {
        "inputs": len(inputs), "written": written, "import_rpc_ms": import_ms,
        "documents": len(documents), "visible_passages": current.total(),
        "unchanged_occurrences": (previous & current).total(),
        "distinct_passage_texts": len(current),
        "distinct_texts_absent_from_previous_bank": len(current.keys() - previous.keys()),
        "at_write": writes,
        "first_query_ms": first_ms, "at_first_query": first,
        "all_queries_wall_ms": round(first_ms + sum(warm_ms), 4),
        "warm_samples_ms": warm_ms,
        "warm_query": summarize({"query": warm_ms})["query"] if warm_ms else None,
        "at_warm_queries": warm,
    }, reply


def run(binary, python, model, base, added, modified, schedule, require_incremental):
    from review_service import configuration, Server, require
    results = {}
    docs = {}
    with tempfile.TemporaryDirectory(prefix="arco-manuals-e5-") as directory:
        probe = Probe(Path(directory), python, require_incremental)
        config = configuration(directory)
        settings = json.loads(config.read_text())
        settings["vaults"]["v"]["semantic"] = {"python": str(probe.executable), "model": str(model)}
        config.write_text(json.dumps(settings))
        with Server(binary, config) as client:
            results["base"], _ = phase(client, probe, docs, base, len(base), WARM_READS)
            if schedule == "interleaved":
                arrivals = []
                for item in added:
                    sample, final = phase(client, probe, docs, [item], 1, 0)
                    inference = sample["at_first_query"]
                    arrivals.append({
                        "key": item["key"], "visible_passages": sample["visible_passages"],
                        "distinct_texts_absent_from_previous_bank": sample["distinct_texts_absent_from_previous_bank"],
                        "import_rpc_ms": sample["import_rpc_ms"],
                        "write_passages_encoded": sample["at_write"]["passages_encoded"],
                        "first_query_ms": sample["first_query_ms"],
                        "passages_encoded": inference["passages_encoded"],
                        "encoded_passage_utf8_bytes": inference["encoded_passage_utf8_bytes"],
                        "encoded_matching_unchanged_occurrences": inference["encoded_matching_unchanged_occurrences"],
                        "passage_encode_ms": inference["passage_encode_ms"],
                        "query_encode_ms": inference["query_encode_ms"],
                        "worker_peak_rss_mib": inference["worker_process_peak_rss_mib"],
                    })
                results["arrivals"] = arrivals
                results["sum_arrivals"] = {
                    "queries": len(arrivals),
                    "first_queries_ms": round(sum(row["first_query_ms"] for row in arrivals), 4),
                    "import_rpc_ms": round(sum(row["import_rpc_ms"] for row in arrivals), 4),
                    "first_queries_encoded_passages": sum(row["passages_encoded"] for row in arrivals),
                    "encoded_matching_unchanged_occurrences": sum(
                        row["encoded_matching_unchanged_occurrences"] for row in arrivals
                    ),
                    "first_queries_passage_encode_ms": round(sum(row["passage_encode_ms"] for row in arrivals), 4),
                    "first_queries_query_encode_ms": round(sum(row["query_encode_ms"] for row in arrivals), 4),
                    "encoded_passage_utf8_bytes": sum(row["encoded_passage_utf8_bytes"] for row in arrivals),
                    "sum_visible_passages": sum(row["visible_passages"] for row in arrivals),
                    "sum_distinct_new_texts": sum(row["distinct_texts_absent_from_previous_bank"] for row in arrivals),
                }
                return results, final
            warm_reads = len(added) - 1 if schedule == "batch-20" else WARM_READS
            results["add_20"], final = phase(client, probe, docs, added, len(added), warm_reads)
            if schedule == "batch-20":
                return results, final
            results["replay_20"], replay = phase(client, probe, docs, added, 0, WARM_READS)
            require(replay == final, "identical result and revision on replay")
            results["modify_one"], modified_reply = phase(client, probe, docs, [modified], 1, WARM_READS)
            require(modified_reply["revision"] > final["revision"], "new revision on edit")
            if require_incremental:
                require(results["modify_one"]["at_first_query"]["passages_encoded"] <= 1,
                        "one edited line requires at most one passage encoding")
        # A new service process loses its in-memory matrix. The probe counts
        # whether a release reconstructs it from stored vectors or by inference.
        with Server(binary, config, "reader") as reader:
            results["reopen"], reopened = phase(reader, probe, docs, [], 0, WARM_READS, reopened=True)
            require(reopened == modified_reply, "same complete reply after reopen")
        return results, final


def main():
    from r08_knowledge_eurlex import sha256
    from r08_manual_writes import load_workload
    from review_service import require
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("binary", type=Path)
    p.add_argument("corpus", type=Path)
    p.add_argument("--python", type=Path, required=True)
    p.add_argument("--model", type=Path, required=True)
    p.add_argument("--batch-20-queries-only", action="store_true",
                   help="After adding the 20 manuals, read once and repeat 19 times on that revision.")
    p.add_argument("--require-incremental", action="store_true",
                   help="Require one encoding per new distinct passage and zero encodings of retained passages.")
    args = p.parse_args()
    binary, python, model = args.binary.resolve(strict=True), args.python.absolute(), args.model.resolve(strict=True)
    checkpoint = json.loads(MODEL_BANK.read_text())["models"]["base"]
    require(all(sha256(model / name) == expected for name, expected in checkpoint["files_sha256"].items()),
            "frozen E5-base files")
    base, added, modified = load_workload(args.corpus)
    require(len(base) == 10 and len(added) == 20, "split")
    report = {
        "binary_sha256": sha256(binary), "fixture_sha256": sha256(FIXTURE),
        "model": checkpoint, "platform": platform.platform(), "query": QUESTION, "top_k": 3,
        "protocol": "Single persistent MCP session on a disposable Buffer vault for each schedule. "
                    "The worker executes its embedded code offline using E5-base on CPU. A POSIX test shim "
                    "wraps the real SentenceTransformer constructor and encode methods, records durations "
                    "and hashes each input after inference. Query wall times include this instrumentation. "
                    "Input bytes are UTF-8 before tokenization and model truncation. Peak RSS (MiB) is the "
                    "worker process lifetime high-water mark from POSIX getrusage sampled after calls. "
                    "Unchanged counts compare multisets of identical UTF-8 input texts across successive banks. "
                    "The benchmark measures maintenance and latency, not answer quality.",
    }
    if args.require_incremental:
        report["acceptance"] = (
            "At every write and warm read: no passage inference. At first query: encode exactly one "
            "occurrence of every new distinct passage text. On restart encode all distinct texts."
        )
    if args.batch_20_queries_only:
        report["batch_20_queries"], _ = run(binary, python, model, base, added, modified, "batch-20",
                                            args.require_incremental)
    else:
        report["batch"], final = run(binary, python, model, base, added, modified, "batch", args.require_incremental)
        report["interleaved"], second = run(binary, python, model, base, added, modified, "interleaved",
                                            args.require_incremental)
        require(final == second, "identical final graph/query response for the two read schedules")
    print(json.dumps(report, indent=2, ensure_ascii=False))


if __name__ == "__main__":
    if sys.argv[1:2] == ["--probe"]:
        observe_worker(Path(sys.argv[2]), sys.argv[3:])
    else:
        main()
