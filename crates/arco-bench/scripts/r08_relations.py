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
from r08_assignment import assign_matches
from r08_bank_v2 import validate_qualifier
from r08_v2_equivalence import conditions_equivalent, endpoint_equivalent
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
    return {w.casefold() for w in words if any(ch.isalnum() for ch in w) and w.casefold() not in FUNCTION_WORDS}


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
            if not other or not content(extra) & content(tokens(other)):
                return True
    return False


def same_relation(p, claim, protocol, with_condition=True):
    if p["predicate"] != claim["predicate"] or p["modality"] != claim["modality"]:
        return False
    orders = [(p["subject"], p["object"])]
    if claim["predicate"] in protocol["symmetric"]:
        orders.append((p["object"], p["subject"]))
    v2 = protocol["version"] == "r08-rel-01/2"

    def endpoint(name, reference, other):
        if v2:
            return endpoint_equivalent(name, reference, other, claim["evidence"], equivalent)
        return equivalent(name, reference, other)

    for v in variants(claim):
        for subject, obj in orders:
            if not (endpoint(subject, v["subject"], v["object"]) and endpoint(obj, v["object"], v["subject"])):
                continue
            if not with_condition:
                return True
            cond, gold = p["condition"], v["condition"]
            if cond is None or gold is None:
                if cond is gold:
                    return True
                continue
            other = v["subject"] + " " + v["object"]
            if v2:
                if conditions_equivalent(cond, gold, other, equivalent):
                    return True
            elif equivalent(cond, gold, other):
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


def scoring_manifest(bank):
    scripts = Path(__file__).parent
    names = ("r08_relations.py", "r08_assignment.py", "r08_v2_equivalence.py", "r08_bank_v2.py", "r03_evaluate.py")
    # Hash source text with LF so a Windows checkout identifies the same evaluator.
    return {"data_manifest_sha256": digest((bank / "manifest.json").read_bytes()),
            "upstream_commit": "3804ce00e6697ec4fa552458fb02ab361d0da5a4",
            "sources_utf8_lf_sha256": {name: digest((scripts / name).read_text(encoding="utf-8").encode())
                                      for name in names}}


def review_passages(docs, outputs):
    ids = {p["id"] for p in outputs}
    require(len(outputs) == len(ids) == 60, "review60 requires 60 distinct records, including abstentions")
    selected = [d for d in docs if d["id"] in ids]
    require(len(selected) == 60, "review60 requires passages from this bank")
    return selected


def review_identity(seal_path, docs, submission_digest):
    """Compare against the holder's independent record, if supplied."""
    if seal_path is None:
        return {"seal_file_sha256": None, "ids_verified": False, "submission_verified": False}
    raw = seal_path.read_bytes()
    seal = json.loads(raw)
    require(isinstance(seal, dict) and isinstance(seal.get("ids"), list), "sealed sample needs an ID list")
    ids = seal["ids"]
    require(len(ids) == 60 and all(isinstance(item, str) for item in ids) and len(set(ids)) == 60,
            "sealed sample requires 60 distinct IDs")
    require(set(ids) == {doc["id"] for doc in docs}, "submission IDs differ from sealed sample")
    if "submission_sha256" in seal:
        require(seal["submission_sha256"] == submission_digest, "original submission SHA-256 mismatch")
    return {"seal_file_sha256": digest(raw), "ids_verified": True,
            "submission_verified": "submission_sha256" in seal}


def review_gate(quality, original_verified=False):
    """The owner chose the 40 public passages in the original 20/20/20 review."""
    mix_matches = all(quality["by_group"][g]["passages"] == 20 for g in GROUPS)
    applicable = mix_matches and original_verified
    public = quality["public"]
    passed = 10 * public["tp"] > 9 * (public["tp"] + public["fp"])
    return {"population": "public", "strict_threshold": 0.90, "applicable": applicable,
            "precision_defined": public["precision"] is not None, "threshold_met": passed if mix_matches else None,
            "passed": passed if applicable else None}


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


def score_passage(doc, protocol, proposals):
    """Match qualified proposals once per identity, even with multiple citations."""
    text_bytes = doc["text"].encode("utf-8")
    boundaries = {i for i, byte in enumerate(text_bytes) if byte & 0xC0 != 0x80}
    boundaries.add(len(text_bytes))
    claims = doc["claims"]
    evidence, literal = [], {}
    for i, claim in enumerate(claims):
        quotes = [claim["evidence"], *claim.get("evidence_alternatives", [])]
        evidence.append({span for q in quotes for span in spans(doc["text"], q)})
        for variant in variants(claim):
            literal[identity(variant, protocol)] = i

    groups, outside = defaultdict(list), []
    allowed = protocol["predicates"][doc["domain"]]
    # The canonical order also makes the false-positive list reproducible on ties.
    ordered = sorted(proposals, key=lambda p: json.dumps(p, sort_keys=True))
    for index, p in enumerate(ordered):
        if p["predicate"] in allowed:
            groups[identity(p, protocol)].append(index)
        else:
            outside.append(p["predicate"])

    choices, exact, pair_refs = [], [], []
    for key, indices in groups.items():
        matches, strict = {}, set()
        representative = ordered[indices[0]]
        pairs = {j for j, c in enumerate(claims) if same_relation(representative, c, protocol, with_condition=False)}
        for index in indices:
            p = ordered[index]
            interval = p["evidence_bytes"]
            if (p.get("source_valid", True) is not True or not isinstance(interval, list) or len(interval) != 2
                    or any(type(n) is not int or n not in boundaries for n in interval) or interval[0] >= interval[1]):
                continue
            i = literal.get(key)
            if i is not None and tuple(interval) in evidence[i]:
                strict.add(i)
                matches[i] = index
            for j in pairs:
                if (j not in matches and any(interval[0] <= s and e <= interval[1] for s, e in evidence[j])
                        and same_relation(p, claims[j], protocol)):
                    matches[j] = index
        choices.append(matches)
        exact.append(strict)
        pair_refs.append(pairs)

    assignment = assign_matches(choices, exact)
    used = {choices[row][ref] for row, ref in assignment.items()}
    extras = [ordered[i] for indices in groups.values() for i in indices if i not in used]
    pairs = assign_matches(pair_refs, [set() for _ in pair_refs])
    return set(assignment.values()), sum(ref in exact[row] for row, ref in assignment.items()), extras, outside, len(pairs)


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
        correct, exact_tp, extras, outside, pairs = score_passage(d, protocol, proposals)
        count = len(d["claims"])
        for i, c in enumerate(d["claims"]):
            by_predicate[(d["group"], c["predicate"])]["tp" if i in correct else "fn"] += 1
        for p in extras:
            by_predicate[(d["group"], p["predicate"])]["fp"] += 1
        details.append({"id": d["id"], "domain": d["domain"], "lang": d["lang"], "group": d["group"],
                        "family": d.get("family", d.get("pair")), "gold": count, "tp": len(correct), "exact_tp": exact_tp, "pairs_found": pairs,
                        "fp": len(extras), "fn": count - len(correct), "out_of_scope": outside,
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
    return {"total": summarize(details), "public": summarize(public), "public_recall_bootstrap": paired_recall(public),
            "diagnosis_pairs": {"found": sum(r["pairs_found"] for r in public), "gold": sum(r["gold"] for r in public),
                                "rule": "one-to-one matches of predicate, direction, modality and equivalent endpoints; condition and citation ignored"},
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
    commands.add_parser("scoring-manifest", help="print the reproducible evaluator and data fingerprint")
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
    review = commands.add_parser("review60", help="score 60 distinct bank passages, reporting total, public and stress")
    review.add_argument("--sealed-sample", type=Path, help="holder's independent JSON with ids and optional original submission_sha256")
    review.add_argument("predictions", type=Path)
    review.add_argument("output", type=Path)
    args = parser.parse_args()
    protocol, docs = load_bank(args.bank)
    path = args.bank / "manifest.json"
    frozen = manifest(args.bank, protocol, docs)
    if args.action == "freeze":
        require(not path.exists(), "manifest already exists; create a new bank version to refreeze")
        write(path, frozen)
        return
    require(read(path) == frozen, "frozen files differ from manifest")
    evaluator = scoring_manifest(args.bank)
    if args.action == "scoring-manifest":
        print(json.dumps(evaluator, indent=2))
        return
    if protocol["version"] == "r08-rel-01/2":
        require(read(args.bank / "scoring-manifest.json") == evaluator, "evaluator differs from scoring manifest")
    if args.action == "inputs":
        write(args.output, [blind(d) for d in docs])
    elif args.action == "positive-control":
        print(json.dumps(positive_control(args.binary.resolve(strict=True), docs, protocol), indent=2))
    elif args.action in ("b0", "score", "review60"):
        report = {"manifest_sha256": digest(path.read_bytes()), "protocol": protocol["version"]}
        if protocol["version"] == "r08-rel-01/2":
            report["scoring_manifest_sha256"] = digest((args.bank / "scoring-manifest.json").read_bytes())
        if args.action == "b0":
            binary = args.binary.resolve(strict=True)
            outputs, timings = native(binary, docs, protocol)
            report.update({"pipeline": "B0/native-compatibility-txt", "binary_sha256": digest(binary.read_bytes()),
                           "platform": platform.platform(), "performance": timings})
        else:
            submission = args.predictions.read_bytes()
            candidate = json.loads(submission)
            require(isinstance(candidate["pipeline"], str) and candidate["pipeline"].strip(), "pipeline version required")
            outputs = candidate["passages"]
            report["pipeline"] = candidate["pipeline"]
            if args.action == "review60":
                docs = review_passages(docs, outputs)
                report["submission_sha256"] = digest(submission)
                report["review_identity"] = review_identity(args.sealed_sample, docs, report["submission_sha256"])
        report["quality"] = evaluate(docs, protocol, outputs)
        if args.action == "review60":
            report["review_gate"] = review_gate(report["quality"], report["review_identity"]["submission_verified"])
        if args.action == "score" and args.against:
            baseline = read(args.against)
            require(baseline["manifest_sha256"] == report["manifest_sha256"], "baseline bank mismatch")
            require(baseline.get("scoring_manifest_sha256") == report.get("scoring_manifest_sha256"),
                    "baseline evaluator mismatch")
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
