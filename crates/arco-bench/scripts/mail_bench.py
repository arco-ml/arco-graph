#!/usr/bin/env python3
"""Check a mailbox vault built by mail_archive.py against headers and Graph metadata.

  python mail_bench.py WORK BINARY [--sample N] [--seed S]

The expected answers come from WORK/documents.jsonl (the extracted headers and metadata);
the observed answers come from the reader session through MCP stdio. Writes
WORK/bench-structure.json and a log in the log root.
"""
import argparse
from collections import defaultdict
import json
from pathlib import Path
import random
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
from review_service import Server  # noqa: E402
from mail_archive import Log  # noqa: E402


def load(work):
    folders, senders, replies, lines = defaultdict(set), defaultdict(set), {}, []
    own = set()
    with open(work / "documents.jsonl", encoding="utf-8") as stream:
        for row in stream:
            doc = json.loads(row)
            if "#allegato/" in doc["key"]:
                continue
            for c in doc["claims"]:
                s, p, o = c["subject"], c["predicate"], c["object"]
                if p == "in_cartella":
                    folders[s["name"]].add(o["name"])
                    own.add(s["name"])
                elif p == "ha_inviato":
                    senders[s["name"]].add(o["name"])
                elif p == "risponde_a":
                    replies[s["name"]] = o["name"]
            msg = next(c["subject"]["name"] for c in doc["claims"] if c["predicate"] == "in_cartella")
            for seg in doc["segments"][1:]:
                for line in seg["text"].split("\n"):
                    if len(line.split()) >= 12 and not line.startswith(("---", ">")):
                        lines.append((doc["key"], msg, line))
                        break
                else:
                    continue
                break
    return folders, senders, replies, lines, own


def timed(server, lat, method, **params):
    t = time.perf_counter()
    r = server.call(method, **params)
    lat.append((time.perf_counter() - t) * 1000)
    return r


def pct(values, q):
    values = sorted(values)
    return round(values[min(len(values) - 1, int(len(values) * q))], 2) if values else None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("work", type=Path)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--sample", type=int, default=1000)
    parser.add_argument("--seed", type=int, default=20261207)
    p = parser.parse_args()
    log = Log("bench-structure")
    work = p.work.resolve()
    folders, senders, replies, lines, own = load(work)
    rng = random.Random(p.seed)
    report = {"seed": p.seed, "messages": len(folders)}
    log("messaggi", len(folders), "risposte", len(replies), "mittenti", len(senders), "log", log.dir)
    with Server(str(p.binary.resolve()), str(work / "config.json"), "reader") as reader:
        # 1. Folders of every message.
        lat, wrong = [], []
        for msg, expected in folders.items():
            r = timed(reader, lat, "corpus_paths", topic={"kind": "messaggio", "name": msg},
                      steps=["in_cartella"], limit=100)
            got = {path[-1]["object"]["name"] for path in r["paths"]}
            if got != expected:
                wrong.append({"message": msg, "expected": sorted(expected), "got": sorted(got)})
        report["folders"] = {"checked": len(folders), "wrong": len(wrong), "examples": wrong[:5],
                             "p50_ms": pct(lat, .5), "p95_ms": pct(lat, .95)}
        log("cartelle", json.dumps({k: v for k, v in report["folders"].items() if k != "examples"}))

        # 2. Replies whose parent is itself in the archive must resolve to that parent.
        inside = {m: parent for m, parent in replies.items() if parent in own}
        lat, wrong, resolved = [], [], 0
        for msg, parent in inside.items():
            r = timed(reader, lat, "corpus_paths", topic={"kind": "messaggio", "name": msg},
                      steps=["risponde_a", "in_cartella"], limit=100)
            hits = {path[0]["object"]["name"] for path in r["paths"]}
            if hits == {parent}:
                resolved += 1
            else:
                wrong.append({"message": msg, "parent": parent, "got": sorted(hits)})
        report["replies"] = {"with_in_reply_to": len(replies), "parent_in_archive": len(inside),
                             "resolved_to_parent_with_folder": resolved, "wrong": len(wrong),
                             "examples": wrong[:5], "p50_ms": pct(lat, .5), "p95_ms": pct(lat, .95)}
        log("risposte", json.dumps({k: v for k, v in report["replies"].items() if k != "examples"}))

        # 3. Sent counts for the 50 most frequent senders (limit 100, so check truncation too).
        lat, wrong = [], []
        for person, sent in sorted(senders.items(), key=lambda kv: -len(kv[1]))[:50]:
            r = timed(reader, lat, "corpus_paths", topic={"kind": "persona", "name": person},
                      steps=["ha_inviato"], limit=100)
            got = len({path[0]["object"]["name"] for path in r["paths"]})
            distinct = len(sent)
            ok = (got == min(distinct, 100) or (distinct > 100 and r["truncated"]))
            if not ok and got < min(distinct, 100):
                wrong.append({"person_rank": len(lat), "expected_at_least": min(distinct, 100), "got": got,
                              "truncated": r["truncated"]})
        report["senders"] = {"checked": 50, "wrong": len(wrong), "examples": wrong[:5],
                             "p50_ms": pct(lat, .5), "p95_ms": pct(lat, .95)}
        log("mittenti", json.dumps({k: v for k, v in report["senders"].items() if k != "examples"}))

        # 4. Known-item lexical retrieval: one distinctive body line finds its message.
        sample = rng.sample(lines, min(p.sample, len(lines)))
        for method in ("corpus_search", "corpus_similar"):
            lat, ranks = [], []
            for key, msg, line in sample:
                r = timed(reader, lat, method, query=line, limit=10)
                keys = [h["key"] for h in r["hits"]]
                ranks.append(keys.index(key) + 1 if key in keys else None)
            found = [x for x in ranks if x]
            report[method] = {"queries": len(sample), "top1": sum(1 for x in found if x == 1),
                              "top10": len(found), "mrr10": round(sum(1 / x for x in found) / len(sample), 4),
                              "p50_ms": pct(lat, .5), "p95_ms": pct(lat, .95)}
            log(method, json.dumps(report[method]))
    (work / "bench-structure.json").write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n",
                                              encoding="utf-8")


if __name__ == "__main__":
    main()
