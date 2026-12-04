#!/usr/bin/env python3
"""Freeze R08-REL-01, export blind inputs, run native B0, or score candidate proposals."""
import argparse
from collections import Counter, defaultdict
import hashlib
import json
from pathlib import Path
import platform
import random
import re
import tempfile
import time
import unicodedata

from r03_evaluate import distribution, import_cli, metrics
from r08_bank_v2 import validate_qualifier
from review_service import Server, configuration

BANK = Path(__file__).resolve().parents[1] / "fixtures" / "r08-rel-01"
GROUPS = ("software", "logistics", "stress")
ARTIFACTS = ("protocol.json", "audit.json", *(s + ".json" for s in GROUPS))


def require(ok, message):
    if not ok:
        raise ValueError(message)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def read(path):
    return json.loads(path.read_text(encoding="utf-8"))


def write(path, value):
    path.write_text(json.dumps(value, indent=2, ensure_ascii=False, allow_nan=False) + "\n",
                    encoding="utf-8")


def surface(value):
    return unicodedata.normalize("NFC", value.strip())


def identity(claim, protocol):
    subject, obj = surface(claim["subject"]), surface(claim["object"])
    if claim["predicate"] in protocol["symmetric"]:
        subject, obj = sorted((subject, obj))
    cond = claim["condition"]
    return (subject, claim["predicate"], obj, claim["modality"], None if cond is None else surface(cond))


# Equivalent surface forms: the shorter form must occur as a contiguous token run inside the longer one,
# differ by at most MAX_EXTRA_TOKENS, keep a content word and must not absorb words of the other endpoint.
MAX_EXTRA_TOKENS = 4
FUNCTION_WORDS = {"il", "lo", "la", "i", "gli", "le", "l", "un", "uno", "una", "di", "del", "della", "dei", "degli",
                  "delle", "da", "in", "per", "con", "su", "e", "the", "a", "an", "of", "to", "for", "by", "and",
                  "qualora", "se", "quando", "solo", "soltanto", "where", "when", "if", "only"}


def tokens(value):
    return re.findall(r"\w+|[^\w\s]", surface(value))


def content(words):
    return {w for w in words if w.isalnum() and w.casefold() not in FUNCTION_WORDS}


def equivalent(predicted, gold, other=None):
    """True when two literal spans name the same endpoint or qualifier up to a few framing words."""
    a, b = tokens(predicted), tokens(gold)
    if a == b:
        return True
    short, long = sorted((a, b), key=len)
    if not content(short) or len(long) - len(short) > MAX_EXTRA_TOKENS:
        return False
    for start in range(len(long) - len(short) + 1):
        if long[start:start + len(short)] == short:
            extra = long[:start] + long[start + len(short):]
            return not (other and content(extra) & content(tokens(other)))
    return False


def same_relation(p, claim, protocol, with_condition=True):
    if p["predicate"] != claim["predicate"] or p["modality"] != claim["modality"]:
        return False
    orders = [(p["subject"], p["object"])]
    if claim["predicate"] in protocol["symmetric"]:
        orders.append((p["object"], p["subject"]))
    for v in variants(claim):
        for subject, obj in orders:
            if not (equivalent(subject, v["subject"], v["object"]) and equivalent(obj, v["object"], v["subject"])):
                continue
            if not with_condition:
                return True
            cond, gold = p["condition"], v["condition"]
            if cond is None and gold is None or (cond is not None and gold is not None and
                                                 equivalent(cond, gold, v["subject"] + " " + v["object"])):
                return True
    return False


def variants(claim):
    yield claim
    for alt in claim.get("alternatives", []):
        require(alt and set(alt) <= {"subject", "object", "condition"}, "invalid alternative surface forms")
        yield {**claim, **alt}


def spans(text, quote):
    data, needle = text.encode("utf-8"), quote.encode("utf-8")
    require(bool(needle), "empty evidence")
    start = data.find(needle)
    while start >= 0:
        yield (start, start + len(needle))
        start = data.find(needle, start + 1)


def audit_ids(docs, protocol):
    spec = protocol["audit"]
    bins = defaultdict(list)
    for d in docs:
        if d["group"] != "stress":
            bins[d["domain"], d["lang"]].append(d["id"])
    return sorted(key for keys in bins.values() for key in
                  sorted(keys, key=lambda k: digest((spec["seed"] + k).encode()))[:spec["sample_per_domain_language"]])


def load_bank(bank):
    protocol = read(bank / "protocol.json")
    docs, ids, passages, pairs = [], set(), set(), defaultdict(list)
    for group in GROUPS:
        rows = read(bank / (group + ".json"))
        expected = protocol["synthetic_documents"] if group == "stress" else protocol["public_documents"][group]
        require(len(rows) == expected, f"{group}: expected {expected} passages")
        require({r["lang"] for r in rows} == {"it", "en"}, f"{group}: need IT and EN")
        for r in rows:
            key, text = r["id"], r["text"]
            domain = r["domain"] if group == "stress" else group
            require(domain in protocol["predicates"], f"{key}: unknown domain")
            require(key and Path(key).name == key and key not in ids, f"invalid/duplicate id {key}")
            require(text.strip() and " ".join(text.split()) not in passages, f"{key}: duplicate/empty text")
            ids.add(key)
            passages.add(" ".join(text.split()))
            if group == "stress":
                require(r["challenge"] and r["pair"], f"{key}: missing stress metadata")
                pairs[(domain, r["lang"], r["pair"])].append(key)
            else:
                for field in ("family", "source_title", "source_version", "source_license", "locator", "source_url"):
                    require(isinstance(r[field], str) and r[field].strip(), f"{key}: missing {field}")
                require(r["source_url"].startswith("https://"), f"{key}: expected public source URL")
            require(r["claims"] or r["reason"].strip(), f"{key}: unexplained negative")
            seen = set()
            for c in r["claims"]:
                require(c["predicate"] in protocol["predicates"][domain] and c["modality"] in protocol["modalities"],
                        f"{key}: invalid predicate or modality")
                for alt in [c["evidence"], *c.get("evidence_alternatives", [])]:
                    require(alt.strip() and alt in text, f"{key}: unknown alternative evidence")
                for v in variants(c):
                    for field in ("subject", "object"):
                        require(v[field].strip() and v[field] in text, f"{key}: {field} not in passage")
                    if protocol["version"] == "r08-rel-01/2":
                        validate_qualifier(key, v)
                    else:
                        require(v["condition"] is None or v["condition"].strip() and v["condition"] in text,
                                f"{key}: missing condition span")
                    assertion = identity(v, protocol)
                    require(assertion not in seen, f"{key}: duplicate assertion or overlapping alternatives")
                    seen.add(assertion)
            docs.append({**r, "domain": domain, "group": group, "sha256": digest(text.encode())})
    require(all(len(ids) == 2 for ids in pairs.values()), "incomplete stress pair")
    return protocol, docs


def manifest(bank, protocol, docs):
    audit = read(bank / "audit.json")
    require(sorted(r["id"] for r in audit["reviews"]) == audit_ids(docs, protocol),
            "independent review does not cover the preselected sample")
    by_id = {d["id"]: d for d in docs}
    for r in audit["reviews"]:
        require(r["sha256"] == by_id[r["id"]]["sha256"], f"{r['id']}: audited text changed")
    return {"protocol": protocol["version"], "files": {name: digest((bank / name).read_bytes())
            for name in ARTIFACTS}, "passages": len(docs)}


def blind(d):
    return {k: d[k] for k in ("id", "domain", "lang", "text", "sha256")}


def paired_recall(rows, baseline=None):
    """Stratify by domain and resample whole source families, preserving translations."""
    clusters = defaultdict(lambda: defaultdict(Counter))
    for r in rows:
        counts = clusters[r["domain"]][r["family"]]
        counts["tp"] += r["tp"]
        counts["gold"] += r["gold"]
        if baseline is not None:
            ref = baseline[r["id"]]
            require(ref["gold"] == r["gold"], "paired comparison requires identical reference claims")
            counts["tp"] -= ref["tp"]
    rng = random.Random(18031)
    samples = []
    groups = [list(families.values()) for families in clusters.values()]
    for _ in range(2000):
        hits = gold = 0
        for families in groups:
            for cluster in rng.choices(families, k=len(families)):
                hits += cluster["tp"]
                gold += cluster["gold"]
        if gold:
            samples.append(hits / gold)
    samples.sort()
    return {"draws_with_gold": len(samples), "source_families": sum(map(len, groups)),
            "percentile_95": [samples[int((len(samples)-1) * q)] for q in (0.025, 0.975)] if samples else None}


def evaluate(docs, protocol, outputs):
    by_id = {p["id"]: p for p in outputs}
    require(len(outputs) == len(by_id) == len(docs) and set(by_id) == {d["id"] for d in docs},
            "expected one result record per passage, including abstentions")
    details = []
    by_predicate = defaultdict(Counter)
    for d in docs:
        row = by_id[d["id"]]
        require(row["sha256"] == d["sha256"], f"{d['id']}: stale result")
        proposals = row["proposals"]
        require(isinstance(proposals, list) and (proposals or row.get("reason")), f"{d['id']}: missing proposals/abstention")
        gold, evidence = {}, []
        for i, c in enumerate(d["claims"]):
            quotes = [c["evidence"], *c.get("evidence_alternatives", [])]
            evidence.append({s for q in quotes for s in spans(d["text"], q)})
            for v in variants(c):
                gold[identity(v, protocol)] = i
        correct, exact, extras, outside = set(), set(), [], []
        size = len(d["text"].encode("utf-8"))
        for p in proposals:
            if p["predicate"] not in protocol["predicates"][d["domain"]]:
                outside.append(p["predicate"])
                continue
            interval = p["evidence_bytes"]
            valid_span = (p.get("source_valid", True) and isinstance(interval, list) and len(interval) == 2
                          and all(type(n) is int for n in interval) and 0 <= interval[0] < interval[1] <= size)
            i = gold.get(identity(p, protocol))
            if valid_span and i is not None and i not in correct and tuple(interval) in evidence[i]:
                correct.add(i)
                exact.add(i)
                continue
            match = next((j for j, c in enumerate(d["claims"]) if valid_span and j not in correct
                          and any(interval[0] <= s and e <= interval[1] for s, e in evidence[j])
                          and same_relation(p, c, protocol)), None)
            if match is None:
                extras.append(p)
            else:
                correct.add(match)
        pairs = sum(any(p["predicate"] in protocol["predicates"][d["domain"]]
                        and same_relation(p, c, protocol, with_condition=False) for p in proposals)
                    for c in d["claims"])
        for i, c in enumerate(d["claims"]):
            by_predicate[(d["group"], c["predicate"])]["tp" if i in correct else "fn"] += 1
        for p in extras:
            by_predicate[(d["group"], p["predicate"])]["fp"] += 1
        details.append({"id": d["id"], "domain": d["domain"], "lang": d["lang"], "group": d["group"],
                        "family": d.get("family", d.get("pair")), "gold": len(evidence), "tp": len(correct), "exact_tp": len(exact), "pairs_found": pairs,
                        "fp": len(extras), "fn": len(evidence) - len(correct), "out_of_scope": outside,
                        "false_positives": extras})
    def summarize(rows):
        extra = Counter(p for r in rows for p in r["out_of_scope"])
        return {"passages": len(rows), "positive_passages": sum(r["gold"] > 0 for r in rows),
                "gold": sum(r["gold"] for r in rows),
                **metrics(*(sum(r[k] for r in rows) for k in ("tp", "fp", "fn"))),
                "exact_tp": sum(r["exact_tp"] for r in rows),
                "out_of_scope": dict(sorted(extra.items()))}
    public = [r for r in details if r["group"] != "stress"]
    predicates = {}
    for group in GROUPS:
        names = (protocol["predicates"][group] if group != "stress"
                 else sorted({p for values in protocol["predicates"].values() for p in values}))
        predicates[group] = {p: metrics(*(by_predicate[group, p][k] for k in ("tp", "fp", "fn"))) for p in names}
    return {"public": summarize(public), "public_recall_bootstrap": paired_recall(public),
            "diagnosis_pairs": {"found": sum(r["pairs_found"] for r in public), "gold": sum(r["gold"] for r in public),
                                "rule": "predicate, direction, modality and equivalent endpoints; condition and citation ignored"},
            "by_group_and_predicate": predicates,
            "by_group": {g: summarize([r for r in details if r["group"] == g])
            for g in GROUPS}, "by_group_and_language": {f"{g}/{lang}": summarize([
                r for r in details if r["group"] == g and r["lang"] == lang]) for g in GROUPS for lang in ("it", "en")},
            "per_passage": details}


def native(binary, docs, protocol):
    observations, timings = [], {}
    for group in GROUPS:
        subset = [d for d in docs if d["group"] == group]
        with tempfile.TemporaryDirectory(prefix="arco-r08-rel-") as directory:
            config = configuration(directory)
            settings = read(config)
            settings["vaults"]["v"]["extraction_profile"] = "compatibility"
            write(config, settings)
            receipts, raw, imports, peaks = {}, defaultdict(list), [], []
            for d in subset:
                key = d["id"]
                file = Path(directory) / (key + ".txt")
                file.write_bytes(d["text"].encode())
                receipt, elapsed, peak = import_cli(binary, config, key, file)
                require(receipt["written"], f"fresh import skipped {key}")
                receipts[key] = receipt
                imports.append(elapsed)
                if peak is not None:
                    peaks.append(peak)
            with Server(binary, config, session="reader") as api:
                start = time.perf_counter_ns()
                relations = api.call("corpus_relations", branch=0, limit=1000)["relations"]
                query_ms = (time.perf_counter_ns() - start) / 1e6
            require(len(relations) < 1000, "native response reached limit")
            for relation in relations:
                require(relation["sources"], "unattributed native output")
                for cite in relation["sources"]:
                    require(cite["key"] in receipts, "unknown native source key")
                    raw[cite["key"]].append((relation, cite))
            for d in subset:
                key = d["id"]
                receipt = receipts[key]
                lines = d["text"].encode().splitlines(keepends=True)
                proposals = []
                for rel, cite in raw[key]:
                    loc = cite["location"].get("Lines", {})
                    first, last = loc.get("first"), loc.get("last")
                    interval = None
                    if type(first) is int and type(last) is int and 1 <= first <= last <= len(lines):
                        start = sum(map(len, lines[:first - 1]))
                        end = sum(map(len, lines[:last])) - (len(lines[last-1]) - len(lines[last-1].rstrip(b"\r\n")))
                        interval = [start, end]
                    label = rel["predicate"]
                    pred = protocol["aliases_b0"].get(label.casefold(), label.upper())
                    proposals.append({"subject": rel["subject"]["name"], "object": rel["object"]["name"],
                                      "predicate": pred, "condition": None, "modality": "affirmed",
                                      "evidence_bytes": interval, "source_valid": cite["document"] == receipt["document"]
                                      and cite["branch"] == 0 and cite["revision"] == receipt["revision"]})
                observations.append({"id": key, "sha256": d["sha256"], "proposals": proposals,
                                     "reason": "" if proposals else "no_native_relation"})
            timings[group] = {"import_cli_ms": distribution(imports), "query_after_restart_ms": query_ms,
                              "max_import_process_rss_mib": max(peaks, default=None),
                              "query_process_rss_mib": api.peak_mib,
                              "import_receipt_claims": sum(r["claims"] for r in receipts.values()),
                              "public_query_citations": sum(map(len, raw.values()))}
    return observations, timings


def positive_control(binary, docs, protocol):
    text = "L’argomento «Manutenzione» ha motivato l’attività «Controllo filtro»."
    controls = [{"id": f"control-{group}", "group": group, "text": text, "sha256": digest(text.encode())}
                for group in GROUPS]
    outputs, timings = native(binary, controls, protocol)
    expected = {"subject": "Manutenzione", "predicate": "MOTIVA", "object": "Controllo filtro",
                "condition": None, "modality": "affirmed", "evidence_bytes": [0, 78], "source_valid": True}
    require(len(outputs) == len(controls), "missing native positive-control result")
    for doc, row in zip(controls, outputs):
        require(row["id"] == doc["id"] and row["proposals"] == [expected],
                f"{doc['id']}: unexpected relation or citation after restart: {row}")
        counts = timings[doc["group"]]
        require(counts["import_receipt_claims"] == counts["public_query_citations"] == 1,
                f"{doc['id']}: expected one imported and one readable citation")

    # Replay every reference annotation to catch mismatches between the bank and its scorer.
    replay = []
    for d in docs:
        proposals = []
        for claim in d["claims"]:
            proposal = {k: claim[k] for k in ("subject", "predicate", "object", "condition", "modality")}
            proposal["evidence_bytes"] = list(next(spans(d["text"], claim["evidence"])))
            proposals.append(proposal)
        replay.append({"id": d["id"], "sha256": d["sha256"], "proposals": proposals, "reason": "reference replay"})
    scores = evaluate(docs, protocol, replay)["by_group"]
    for group, result in scores.items():
        require(result["tp"] == result["gold"] and result["fp"] == result["fn"] == 0,
                f"{group}: scorer did not recover its frozen references: {result}")
    return {"control_passage": text, "native_after_restart": outputs, "scorer_reference_replay": scores}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bank", type=Path, default=BANK)
    commands = parser.add_subparsers(dest="action", required=True)
    commands.add_parser("freeze")
    commands.add_parser("verify")
    export = commands.add_parser("inputs")
    export.add_argument("output", type=Path)
    b0 = commands.add_parser("b0")
    b0.add_argument("binary", type=Path)
    b0.add_argument("output", type=Path)
    control = commands.add_parser("positive-control", help="check the native extraction path and replay the references")
    control.add_argument("binary", type=Path)
    score = commands.add_parser("score")
    score.add_argument("predictions", type=Path)
    score.add_argument("output", type=Path)
    score.add_argument("--against", type=Path, help="frozen B0 report for paired recall difference")
    args = parser.parse_args()
    protocol, docs = load_bank(args.bank)
    path = args.bank / "manifest.json"
    frozen = manifest(args.bank, protocol, docs)
    if args.action == "freeze":
        require(not path.exists(), "manifest already exists; create a new bank version to refreeze")
        write(path, frozen)
        return
    require(read(path) == frozen, "frozen files differ from manifest")
    if args.action == "inputs":
        write(args.output, [blind(d) for d in docs])
    elif args.action == "positive-control":
        print(json.dumps(positive_control(args.binary.resolve(strict=True), docs, protocol), indent=2))
    elif args.action in ("b0", "score"):
        report = {"manifest_sha256": digest(path.read_bytes()), "protocol": protocol["version"]}
        if args.action == "b0":
            binary = args.binary.resolve(strict=True)
            outputs, timings = native(binary, docs, protocol)
            report.update({"pipeline": "B0/native-compatibility-txt", "binary_sha256": digest(binary.read_bytes()),
                           "platform": platform.platform(), "performance": timings})
        else:
            candidate = read(args.predictions)
            require(isinstance(candidate["pipeline"], str) and candidate["pipeline"].strip(), "pipeline version required")
            outputs = candidate["passages"]
            report["pipeline"] = candidate["pipeline"]
        report["quality"] = evaluate(docs, protocol, outputs)
        if args.action == "score" and args.against:
            baseline = read(args.against)
            require(baseline["manifest_sha256"] == report["manifest_sha256"], "baseline bank mismatch")
            reference = {r["id"]: r for r in baseline["quality"]["per_passage"]}
            public = [r for r in report["quality"]["per_passage"] if r["group"] != "stress"]
            report["public_recall_difference"] = {
                "candidate_minus_baseline": report["quality"]["public"]["recall"] - baseline["quality"]["public"]["recall"],
                "paired_bootstrap": paired_recall(public, reference)}
        write(args.output, report)
    else:
        print(f"{protocol['version']}: {len(docs)} passages verified; manifest SHA-256 {digest(path.read_bytes())}")


if __name__ == "__main__":
    main()
