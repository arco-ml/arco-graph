"""Compare full ordered HTTP evidence responses with the previous full-rebuild binary."""
import argparse
import json
from pathlib import Path
import tempfile

from r08_knowledge_path import (
    FIXTURE, RpcError, check_original, claim, entity, file_hash, has_path,
    put, semantic_configuration, serve,
)
from review_service import require


ABS_TOL = 1e-5
PUBLIC_COPY = "public-copy"
PRIVATE_COPY = "reserved-copy"


def scenario(binary, config, tokens, fixture):
    cases, control, secret = fixture["cases"], fixture["control"], fixture["private"]
    first = cases[0]
    questions = [q for case in cases for q in case["questions"]] + [control["query"]]
    outputs = {}
    docs = {}

    def snapshot(call, label, keys, who="reader", **view):
        responses = []
        for q in questions:
            response = call(who, "corpus_knowledge_path", query=q, limit=20, **view)
            actual = [hit["key"] for hit in response["hits"]]
            require(len(keys) == len(actual) and set(actual) == set(keys), f"{label} visible keys")
            responses.append(response)
        outputs[label] = responses
        return responses

    with serve(binary, config, tokens) as (call, _):
        for i, case in enumerate(cases):
            finding = entity("finding", case["finding"])
            docs[case["anchor"]] = put(call, case["anchor"], case["passage"],
                [claim(entity("problem", case["problem"]), "assigned_to", finding)])
            docs[case["record"]] = put(call, case["record"], case["evidence"],
                [claim(finding, "adopted", entity("decision", case["decision"]))])
            if i == 0:
                snapshot(call, "seed", docs)
        docs[control["key"]] = put(call, control["key"], control["passage"])
        docs[PUBLIC_COPY] = put(call, PUBLIC_COPY, first["passage"])
        public_keys = set(docs)
        before = snapshot(call, "before", public_keys)
        cut = before[0]["revision"]
        response = before[0]
        by_key = {h["key"]: h for h in response["hits"]}
        anchor = by_key[first["anchor"]]
        require(anchor["excerpt"] == by_key[PUBLIC_COPY]["excerpt"] and
                anchor["document"] != by_key[PUBLIC_COPY]["document"] and
                by_key[PUBLIC_COPY]["paths"] == [], "distinct occurrences of the same text")
        require(has_path({"hits": [anchor]}, first, docs), "cited public decision")
        for source in docs.values():
            check_original(call, "reader", source)

        branch = call("writer", "branch_control", action="fork", branch=0, name="confidential",
                      premise="reserved annex", policy={"ring": "Secret", "scopes": [2]})["branch_id"]
        finding = entity("finding", first["finding"])
        clause = claim(finding, "adopted", entity("decision", secret["decision"]))
        uid = next(p["via_uid"] for p in anchor["paths"] if p["next"])
        docs[secret["key"]] = put(call, secret["key"], secret["evidence"], [clause], branch,
                                  [{"entity": finding, "uid": uid}])
        docs[PRIVATE_COPY] = put(call, PRIVATE_COPY, first["passage"], branch=branch)
        private = snapshot(call, "fork", docs, "writer", branch=branch)
        private_by_key = {h["key"]: h for h in private[0]["hits"]}
        private_hit = private_by_key[first["anchor"]]
        copies = [private_by_key[k] for k in (first["anchor"], PUBLIC_COPY, PRIVATE_COPY)]
        require(len({h["document"] for h in copies}) == 3 and len({h["excerpt"] for h in copies}) == 1
                and copies[2]["paths"] == [], "distinct public and private occurrences and their evidence")
        require(has_path({"hits": [private_hit]}, {**first, "record": secret["key"],
                         "decision": secret["decision"]}, docs), "cited private decision")
        check_original(call, "writer", docs[PRIVATE_COPY])
        try:
            call("reader", "corpus_knowledge_path", query=questions[0], branch=branch)
        except RpcError as exc:
            require("branch" in str(exc).lower(), "hidden fork access")
        else:
            raise AssertionError("private fork became readable")
        require(call("reader", "get_raw_blob", uid=docs[PRIVATE_COPY]["document"])["bytes"] is None,
                "private occurrence is inaccessible despite identical public text")
        after = snapshot(call, "after_private_read", public_keys)
        require(before == after, "exact public replies after privileged warmup")
        put(call, first["record"], "These minutes have been withdrawn.")
        changed = snapshot(call, "withdrawn", public_keys)
        remaining = next(h for h in changed[0]["hits"] if h["key"] == first["anchor"])
        require(remaining["paths"] and all(p["next"] is None for p in remaining["paths"]),
                "decision withdrawal preserves the anchor")
        require(snapshot(call, "history", public_keys, revision=cut) == before,
                "exact historical replies after withdrawal")
    with serve(binary, config, tokens) as (call, _):
        require(snapshot(call, "reopened_fork", docs, "writer", branch=branch) == private,
                "exact fork replies after reopen with a different first reader")
        require(snapshot(call, "reopened_history", public_keys, revision=cut) == before,
                "exact historical public replies after privileged restart")
        require(snapshot(call, "reopened_current", public_keys) == changed, "exact current replies after reopen")
        check_original(call, "reader", docs[first["record"]])
    return outputs


def compare(reference, candidate):
    require(reference.keys() == candidate.keys(), "same observed views")
    stages = {}
    for label, responses in reference.items():
        count, largest = 0, 0.0
        for q, (a, b) in enumerate(zip(responses, candidate[label], strict=True)):
            require(a.keys() == b.keys() and all(a[k] == b[k] for k in a if k != "hits"),
                    f"{label}/{q} query metadata")
            for left, right in zip(a["hits"], b["hits"], strict=True):
                delta = abs(left["score"] - right["score"])
                require(left.keys() == right.keys() and
                        all(left[k] == right[k] for k in left if k != "score"),
                        f"{label}/{q}: ordered result differs for {left['key']} vs {right['key']}")
                require(delta <= ABS_TOL, f"{label}/{q}: score delta {delta} for {left['key']}")
                count += 1
                largest = max(largest, delta)
        stages[label] = {"queries": len(responses), "ordered_hits": count, "max_absolute_score_delta": largest}
    return stages


def identical_text_scores(snapshots):
    largest, comparisons = 0.0, 0
    for replies in snapshots.values():
        for reply in replies:
            groups = {}
            for hit in reply["hits"]:
                groups.setdefault(hit["excerpt"], []).append(hit["score"])
            for scores in groups.values():
                if len(scores) > 1:
                    largest = max(largest, max(scores) - min(scores))
                    comparisons += 1
    return {"duplicate_groups_compared": comparisons, "max_spread": largest}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--encoder", type=Path, required=True, help="arco-e5 plugin program")
    parser.add_argument("--model", type=Path, required=True)
    args = parser.parse_args()
    fixture = json.loads(FIXTURE.read_text())
    logs = []
    for binary in (args.reference, args.candidate):
        with tempfile.TemporaryDirectory(prefix="arco-passage-parity-") as directory:
            cfg, tokens = semantic_configuration(directory, binary, args.encoder, args.model)
            logs.append(scenario(binary, cfg, tokens, fixture))
    print(json.dumps({"reference_sha256": file_hash(args.reference), "candidate_sha256": file_hash(args.candidate),
        "fixture_sha256": file_hash(FIXTURE), "model_weights_sha256": file_hash(args.model / "model.safetensors"),
        "score_absolute_tolerance": ABS_TOL, "strict_within_each_binary": True,
        "identical_text_scores_reference": identical_text_scores(logs[0]),
        "identical_text_scores_candidate": identical_text_scores(logs[1]),
        "cases": compare(*logs)}, indent=2))


if __name__ == "__main__":
    main()
