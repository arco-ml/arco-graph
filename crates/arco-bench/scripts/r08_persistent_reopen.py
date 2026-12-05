"""Measure fresh processes on a populated Fjall vault with a real, local E5 worker.

Run once with --expect ram on the reference, then --expect persistent --reference
with the previous JSON on the candidate. The public fixtures and query order are frozen.
"""
import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import platform
import tempfile
from time import perf_counter_ns

from r08_knowledge_eurlex import BANK, REFERENCE, import_passages, load, quality, sha256
from r08_manual_encoder import FIXTURE, Probe, QUESTION, bank, digest, elapsed
from r08_manual_writes import load_workload
from review_service import Server, configuration, require, summarize


def response_hash(value):
    return hashlib.sha256(json.dumps(value, ensure_ascii=False, sort_keys=True,
                                     separators=(",", ":")).encode()).hexdigest()


def vault_bytes(root):
    return sum(f.stat().st_size for f in (root / "vault").rglob("*") if f.is_file())


def expected_encodes(events, passages, questions):
    actual = Counter(h for e in events if e["kind"] == "passages" for h in e["hashes"])
    observed_questions = [h for e in events if e["kind"] == "query" for h in e["hashes"]]
    require(actual == Counter(passages), f"document encodings expected {len(passages)}, observed {actual.total()}")
    require(observed_questions == [digest(q) for q in questions], "every query encoded exactly once")
    return {"encoded_passages": actual.total(), "encoded_questions": len(observed_questions),
            "model_load_ms": [e["ms"] for e in events if e["kind"] == "model_load"],
            "model_versions": [e["versions"] for e in events if e["kind"] == "model_load"],
            "worker_source_sha256": [e["source_sha256"] for e in events if e["kind"] == "worker"],
            "worker_peak_mib": max((e["peak_mib"] for e in events if "peak_mib" in e), default=None)}


def ask(reader, q, limit=10, **view):
    start = perf_counter_ns()
    result = reader.call("corpus_knowledge_path", query=q, limit=limit, **view)
    return result, elapsed(start)


def measure(args, name, model, baseline):
    with tempfile.TemporaryDirectory(prefix="arco-e5-persistence-") as directory:
        root = Path(directory)
        probe = Probe(root, args.python.absolute(), False)
        config = configuration(directory)
        settings = load(config)
        semantic = {"python": str(probe.executable), "model": str(model)}
        if args.disable_cache:
            semantic["persistent_cache"] = False
        settings["vaults"]["v"]["semantic"] = semantic
        config.write_text(json.dumps(settings))
        start = perf_counter_ns()
        with Server(args.binary, config) as writer:
            if name == "eurlex":
                passages = {p["id"]: p["text"] for p in load(BANK / "passages.json")["passages"]}
                questions = load(BANK / "questions.json")["questions"]
                docs = import_passages(writer, passages)
                keys = {digest(p) for p in passages.values()}
            else:
                base, added, edited = load_workload(args.manuals)
                docs = {d["key"]: d for d in base + added}
                keys = set(bank(docs))
                questions = [{"id": "manuals", "text": QUESTION}]
                for doc in docs.values():
                    require(writer.call("corpus_import", document=doc)["written"], "new manual")
        require(not probe.drain(), "imports alone do not start a worker")
        result = {"inputs": len(docs), "distinct_passages": len(keys), "import_ms": elapsed(start),
                  "vault_before_read_bytes": vault_bytes(root), "processes": []}
        fingerprints, rankings = {}, {}
        first = questions[0]["text"]
        for seq in range(args.reopens + 1):
            with Server(args.binary, config, "reader") as reader:
                response, cold_ms = ask(reader, first)
                expected = keys if seq == 0 or args.expect == "ram" else set()
                first_read = expected_encodes(probe.drain(), expected, [first])
                require(len(first_read["model_load_ms"]) == 1, "one real E5 startup per fresh process")
                require(bool(response["hits"]), "nonempty response")
                initial = response_hash(response)
                cut = response["revision"]
                samples = []
                for q in questions * (3 if name == "manuals" else 1):
                    reply, ms = ask(reader, q["text"])
                    qid = q["id"]
                    signature = response_hash(reply)
                    require(signature == fingerprints.setdefault(qid, signature), "full ranked answer reproducible")
                    if q["text"] == first:
                        require(signature == initial, "identical cold and warm replies")
                    if name == "eurlex":
                        rankings[qid] = [h["key"] for h in reply["hits"]]
                        for hit in reply["hits"]:
                            key = hit["key"]
                            uid, revision, location = docs[key]
                            require((hit["document"], hit["revision"], hit["location"]) ==
                                    (uid, revision, location) and hit["excerpt"] == passages[key]
                                    and hit["paths"] == [], "authorized original and coordinate")
                    samples.append(ms)
                repetitions = 3 if name == "manuals" else 1
                warm = expected_encodes(probe.drain(), [], [q["text"] for q in questions] * repetitions)
            result["processes"].append({"population" if seq == 0 else "reopen": seq,
                "first_query_ms": cold_ms, "first": first_read, "warm_query_ms": summarize({"query": samples})["query"],
                "warm_samples_ms": samples, "warm": warm, "wait4_peak_mib": reader.peak_mib,
                "vault_after_close_bytes": vault_bytes(root)})
        result["ordered_answer_sha256"] = response_hash(fingerprints)
        if name == "eurlex":
            result["quality"] = quality(questions, rankings, load(REFERENCE)["results"], 10)
            require(not result["quality"]["all"]["order_mismatch_ids"], "all frozen top-10 rankings")
        else:
            with Server(args.binary, config) as writer:
                require(writer.call("corpus_import", document=edited)["written"], "edit writes one revision")
            require(not probe.drain(), "offline edit does not encode")
            current = dict(docs)
            current[edited["key"]] = edited
            new_keys = set(bank(current))
            require(len(new_keys - keys) == 1, "one new passage")
            with Server(args.binary, config, "reader") as reader:
                changed, ms = ask(reader, first)
                edit = expected_encodes(probe.drain(), new_keys if args.expect == "ram" else new_keys - keys, [first])
                require(changed["revision"] == cut + 1, "edit and cache leave document head consistent")
                historic, history_ms = ask(reader, first, revision=cut)
                past = expected_encodes(probe.drain(), keys - new_keys if args.expect == "ram" else [], [first])
                require(response_hash(historic) == initial, "historic complete ranked evidence")
            result["edited_after_shutdown"] = {"first": edit, "first_query_ms": ms, "history": past,
                "history_query_ms": history_ms, "answer_sha256": response_hash(changed)}
            if args.expect == "persistent":
                result["configuration_toggle"] = {}
                for enabled in (False, True):
                    semantic["persistent_cache"] = enabled
                    config.write_text(json.dumps(settings))
                    with Server(args.binary, config, "reader") as reader:
                        old, ms = ask(reader, first, revision=cut)
                        observation = expected_encodes(probe.drain(), [] if enabled else keys, [first])
                        require(response_hash(old) == initial, "exact history with cache option toggled")
                    result["configuration_toggle"]["enabled" if enabled else "disabled"] = {
                        "first_query_ms": ms, "first": observation}
        if baseline:
            require(result["ordered_answer_sha256"] == baseline["ordered_answer_sha256"],
                    "full evidence, order and scores identical to previous release")
            if name == "manuals":
                require(result["edited_after_shutdown"]["answer_sha256"] == baseline["edited_after_shutdown"]["answer_sha256"],
                        "full edited answer identical to previous release")
        return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("manuals", type=Path)
    parser.add_argument("--python", type=Path, required=True)
    parser.add_argument("--model", type=Path, required=True)
    parser.add_argument("--expect", choices=["ram", "persistent"], required=True)
    parser.add_argument("--reopens", type=int, default=3)
    parser.add_argument("--corpus", choices=["both", "manuals", "eurlex"], default="both")
    parser.add_argument("--reference", type=Path)
    parser.add_argument("--disable-cache", action="store_true", help="Test the RAM-only option on the candidate")
    args = parser.parse_args()
    require(args.reopens > 0 and not (args.disable_cache and args.expect != "ram"), "valid measurement mode")
    args.binary = args.binary.resolve(strict=True)
    model = args.model.resolve(strict=True)
    protocol = load(BANK / "protocol.json")
    checkpoint = protocol["models"]["base"]
    require(all(sha256(model / f) == h for f, h in checkpoint["files_sha256"].items()), "frozen E5 artifacts")
    for key in ("questions", "passages"):
        require(sha256(BANK / f"{key}.json") == protocol[f"{key}_sha256"], f"frozen EUR-Lex {key}")
    reference = load(args.reference) if args.reference else {}
    result = {"expect": args.expect, "reference": reference.get("binary_sha256"), "binary_sha256": sha256(args.binary),
              "model": checkpoint, "platform": platform.platform(), "manual_manifest_sha256": sha256(FIXTURE),
              "eurlex_passages_sha256": protocol["passages_sha256"], "eurlex_questions_sha256": protocol["questions_sha256"],
              "measurement": "MCP stdio, read-only client, process restart each round; Buffer, OS caches unmanaged. "
                             "Cold includes vault/worker/model startup. Worker RSS is its own high-water mark. "
                             "wait4 RSS may include the worker and must not be added to worker RSS. "
                             "Vault size is all regular file lengths after process shutdown. Query timing includes probe overhead."}
    for name in (["manuals", "eurlex"] if args.corpus == "both" else [args.corpus]):
        result[name] = measure(args, name, model, reference[name] if args.reference else None)
    print(json.dumps(result, indent=2, ensure_ascii=False))


if __name__ == "__main__":
    main()
