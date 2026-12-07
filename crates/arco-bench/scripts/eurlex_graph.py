#!/usr/bin/env python3
"""Check bilingual article identity, cited links and replay in a disposable Fjall vault.

python3 eurlex_graph.py articles.json /path/to/arco-graphd > graph.json
Input is the public original-edition corpus produced by eurlex_corpus.py.
"""
import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import re
import tempfile
import time

from review_service import Server, configuration, require


CELEX = {"ai-act": "32024R1689", "gdpr": "32016R0679"}
DEFINITIONS = {("ai-act", 3), ("gdpr", 4)}
# Direct references in the numbered definitions, in the two original editions.
GDPR_POINT = {
    "en": re.compile(r"\bArticle\s+(\d+),\s*point\s*\((\d+)\),\s*of Regulation\s*\(EU\)\s*2016/679\b", re.I),
    "it": re.compile(r"\barticolo\s+(\d+),\s*punto\s+(\d+)\),\s*del regolamento\s*\(UE\)\s*2016/679\b", re.I),
}


def entity(act, article=None, point=None):
    kind, name = "regulation", CELEX[act]
    if article is not None:
        kind, name = "article", f"{name}/art/{article}"
    if point is not None:
        kind, name = "point", f"{name}/pt/{point}"
    return {"kind": kind, "name": name}


def claim(subject, predicate, target, segment):
    return {"subject": subject, "predicate": predicate, "object": target, "segment": segment}


def segment(text, first, last):
    return {"text": text, "location": {"Lines": {"first": first, "last": last}}}


def to_document(row):
    act, number, language = row["act"], row["article"], row["lang"]
    article = entity(act, number)
    original = row["title"] + "\n" + row["text"]
    segments = [segment(row["title"], 1, 1)]
    claims = [claim(entity(act), "contiene_articolo", article, 0)]
    if (act, number) in DEFINITIONS:
        for point, body in row["points"].items():
            # Locations refer to the normalized UTF-8 article actually stored as a document.
            start = original.index(body)
            first = original.count("\n", 0, start) + 1
            index = len(segments)
            segments.append(segment(body, first, first + body.count("\n")))
            source = entity(act, number, int(point))
            claims.append(claim(article, "contiene_punto", source, index))
            if act == "ai-act":
                for m in GDPR_POINT[language].finditer(body):
                    target = entity("gdpr", int(m[1]), int(m[2]))
                    claims.append(claim(source, "rinvia_a", target, index))
    return {
        "key": row["url"], "title": row["title"], "original": list(original.encode("utf-8")),
        "ring": "Public", "scope": 0, "segments": segments, "claims": claims,
    }


def evidence(server, rows, documents):
    links = [row for row in rows if row["predicate"] == "rinvia_a"
             and row["subject"] == entity("ai-act", 3, 50)
             and row["object"] == entity("gdpr", 4, 1)]
    require(len(links) == 1, "one AI Act 3(50) → GDPR 4(1) link")
    link = links[0]
    native = server.call("graph_traverse", uid=link["subject_uid"], predicate="rinvia_a",
                         hops=1, direction="Forward")
    require(native["uids"] == [link["object_uid"]], "native traversal resolves the exact target")
    require(any(row["predicate"] == "contiene_punto" and row["subject"] == entity("gdpr", 4)
                and row["object_uid"] == link["object_uid"] for row in rows), "target exists in GDPR")
    native_edge = server.call("graph_get_edge", source=link["subject_uid"],
                              predicate="rinvia_a", target=link["object_uid"])
    require(native_edge["sources"] == link["sources"], "native and corpus citations agree")
    excerpts = {}
    for citation in link["sources"]:
        key = citation["key"]
        source = documents[key]
        require((source["act"], source["article"]) == ("ai-act", 3), "correct source article")
        raw = bytes(server.call("get_raw_blob", uid=citation["document"])["bytes"]).decode()
        require(raw == source["title"] + "\n" + source["text"], "retrievable article text")
        span = citation["location"]["Lines"]
        passage = "\n".join(raw.split("\n")[span["first"] - 1:span["last"]])
        require(source["points"]["50"] in passage, "cited lines contain source point 50")
        excerpts[source["lang"]] = {"document": key, "line_range": span,
                                    "reference": GDPR_POINT[source["lang"]].search(passage).group()}
    require(len(link["sources"]) == 2 and set(excerpts) == {"en", "it"}, "two language witnesses")
    return excerpts


def trial(binary, records):
    sources = {r["url"]: r for r in records}
    expected = {(act, n, lang) for act, last in [("ai-act", 113), ("gdpr", 99)]
                for n in range(1, last + 1) for lang in ("it", "en")}
    require({(r["act"], r["article"], r["lang"]) for r in records} == expected
            and len(sources) == len(records) == len(expected), "complete unique bilingual articles")
    docs = [to_document(r) for r in records]
    with tempfile.TemporaryDirectory(prefix="arco-eurlex-graph-") as directory:
        config = configuration(directory)
        with Server(binary, config) as writer:
            start = time.perf_counter()
            commits = {d["key"]: writer.call("corpus_import", document=d) for d in docs}
            import_s = time.perf_counter() - start
            require(all(c["written"] for c in commits.values()), "first import writes all documents")
            before = writer.call("corpus_relations", limit=1000)
        with Server(binary, config) as writer:
            start = time.perf_counter()
            for doc in reversed(docs):
                c = writer.call("corpus_import", document=doc)
                old = commits[doc["key"]]
                require(not c["written"] and (c["revision"], c["document"]) ==
                        (old["revision"], old["document"]), "same revision and UID after restart")
            replay_s = time.perf_counter() - start
        with Server(binary, config, "reader") as reader:
            after = reader.call("corpus_relations", limit=1000)
            require(after == before and len(after["relations"]) < 1000, "all edges, sources and head stable")
            rows = after["relations"]
            articles = [r for r in rows if r["predicate"] == "contiene_articolo"]
            require(len(articles) == 212 and len({r["object_uid"] for r in articles}) == 212,
                    "one projected article node per article")
            for r in articles:
                seen_langs = set()
                for s in r["sources"]:
                    doc = sources[s["key"]]
                    require(r["object"] == entity(doc["act"], doc["article"])
                            and s["document"] == commits[s["key"]]["document"], "source document identity")
                    stored = bytes(reader.call("get_raw_blob", uid=s["document"])["bytes"])
                    require(stored == (doc["title"] + "\n" + doc["text"]).encode("utf-8"),
                            "lookup returns the complete expression in its own language")
                    seen_langs.add(doc["lang"])
                require(len(r["sources"]) == 2 and seen_langs == {"it", "en"}, "two expressions per article")
            excerpts = evidence(reader, rows, sources)
    return {
        "documents": len(set(c["document"] for c in commits.values())), "article_nodes": len(articles),
        "replay_writes": 0, "head_before_and_after_replay": after["revision"],
        "relations": dict(Counter(r["predicate"] for r in rows)), "ai_act_3_50_to_gdpr_4_1": excerpts,
        "import_seconds": round(import_s, 3), "replay_seconds": round(replay_s, 3),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("articles", type=Path)
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    blob = args.articles.read_bytes()
    result = trial(args.binary.resolve(strict=True), json.loads(blob))
    result["articles_sha256"] = hashlib.sha256(blob).hexdigest()
    result["binary_sha256"] = hashlib.sha256(args.binary.read_bytes()).hexdigest()
    print(json.dumps(result, indent=2, ensure_ascii=False))


if __name__ == "__main__":
    main()
