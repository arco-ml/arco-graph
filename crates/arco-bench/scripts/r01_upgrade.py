#!/usr/bin/env python3
"""Compare a pre-journal service and an R01 service on one synthetic SyncAll vault."""

import argparse
import hashlib
import json
from pathlib import Path
import tempfile

from review_service import Server, configuration, node


def edges(source, targets):
    return [{"source": {"Existing": source}, "predicate": "sample", "target": {"Existing": target}}
            for target in targets]


def put(api, branch, batch):
    return api.call("graph_put_batch", branch=branch, batch=batch)["revision"]


def fork(api, name, policy=None):
    return api.call("branch_control", action="fork", branch=0, name=name, premise="upgrade", policy=policy)["branch_id"]


def diff(api, left, right):
    return api.call("branch_control", action="diff", branch=left[0], revision=left[1],
                    against_branch=right[0], against_revision=right[1])


def replies(api, cuts):
    answers = []
    for branch, revision in cuts:
        view = {"branch": branch, "revision": revision}
        for uid in (1, 2, 3, 5, 6, 301):
            answers.append(api.call("graph_get_node", **view, uid=uid))
            for direction in ("Forward", "Reverse"):
                answers.append(api.call("graph_traverse", **view, uid=uid, predicate="sample", hops=1,
                                        direction=direction))
    for left in cuts:
        for right in cuts:
            answers.append(diff(api, left, right))
    return answers


def check(baseline, candidate, directory):
    config = configuration(directory)
    settings = json.loads(config.read_text())
    settings["vaults"]["v"]["durability"] = "sync_all"
    config.write_text(json.dumps(settings))
    with Server(baseline, config) as api:
        root = put(api, 0, {"nodes": [node("fixture", str(i)) for i in range(300)], "edges": []})
        odd = put(api, 0, {"nodes": [], "edges": edges(1, range(1, 300, 2))})
        dense = put(api, 0, {"nodes": [], "edges": edges(2, range(50, 200))})
        child = fork(api, "child")
        even = put(api, child, {"nodes": [], "edges": edges(3, range(2, 301, 2))})
        child_head = api.call("graph_update_node", branch=child, uid=3, horizon=5)["revision"]
        sibling = fork(api, "sibling")
        sibling_head = put(api, sibling, {"nodes": [], "edges": edges(6, [7])})
        advanced = put(api, 0, {"nodes": [], "edges": edges(4, [6])})
        private = fork(api, "secret", {"ring": "Secret", "scopes": [2]})
        private_head = put(api, private, {"nodes": [node("private", "scope", access_ring="Secret", scope_id=2)],
                                          "edges": edges(4, [1])})
    public = [(0, root), (0, odd), (0, dense), (0, advanced), (child, even),
              (child, child_head), (sibling, sibling_head)]
    windows = {"reader": public, "writer": public + [(private, private_head)]}
    expected = {}
    for session, cuts in windows.items():
        with Server(baseline, config, session) as api:
            expected[session] = replies(api, cuts)

    def compare(session, api):
        assert replies(api, windows[session]) == expected[session], f"retained views differ for {session}"
        if session == "reader":
            try:
                diff(api, (0, dense), (private, private_head))
            except RuntimeError as err:
                assert "unknown branch" in str(err), err
            else:
                raise AssertionError("private branch diff visible to restricted reader")

    settings["vaults"]["v"]["forward_cache_bytes"] = 0
    config.write_text(json.dumps(settings))
    for session in windows:
        with Server(candidate, config, session) as api:
            compare(session, api)
    with Server(candidate, config) as api:
        assert diff(api, (0, dense), (child, child_head)) == {
            "nodes": {"added": 0, "changed": 1, "removed": 0},
            "edges": {"added": 150, "changed": 0, "removed": 0}}
        new = put(api, child, {"nodes": [], "edges": edges(5, [6])})
        assert diff(api, (child, child_head), (child, new))["edges"] == {"added": 1, "changed": 0, "removed": 0}
        merged = api.call("branch_control", action="merge", branch=child)["revision"]
    settings["vaults"]["v"]["forward_cache_bytes"] = 4096
    config.write_text(json.dumps(settings))
    for session in windows:
        with Server(candidate, config, session) as api:
            compare(session, api)
            assert diff(api, (0, advanced), (0, merged)) == {
                "nodes": {"added": 0, "changed": 1, "removed": 0},
                "edges": {"added": 151, "changed": 0, "removed": 0}}
            assert api.call("graph_traverse", uid=6, predicate="sample", hops=1,
                            direction="Reverse")["uids"] == [3, 4, 5]
            assert api.call("graph_get_node", uid=3)["node"]["horizon"] == 5

    # A previous writer advances HEAD without maintaining the change journal.
    # Reopening must detect the gap across both the old and new revision ranges.
    del settings["vaults"]["v"]["forward_cache_bytes"]
    config.write_text(json.dumps(settings))
    with Server(baseline, config) as api:
        legacy_write = api.call("graph_update_node", uid=3, horizon=6)["revision"]
    with Server(candidate, config) as api:
        journaled = put(api, 0, {"nodes": [], "edges": edges(7, [9])})
        assert diff(api, (0, merged), (0, legacy_write))["nodes"] == {"added": 0, "changed": 1, "removed": 0}
        assert diff(api, (0, merged), (0, journaled)) == {
            "nodes": {"added": 0, "changed": 1, "removed": 0},
            "edges": {"added": 1, "changed": 0, "removed": 0}}
    return {"views_by_session": {key: len(cuts) for key, cuts in windows.items()},
            "old_replies_verified_before_and_after_merge_and_reopen": {
                key: len(value) for key, value in expected.items()},
            "mixed_legacy_and_new_merge_added_edges": 151, "legacy_writer_after_upgrade_verified": True,
            "durability": "SyncAll",
            "cache_budgets_on_upgrade_and_reopen_bytes": [0, 4096]}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        binaries = [args.baseline.resolve(strict=True), args.candidate.resolve(strict=True)]
        result = check(*binaries, work)
    result["binary_sha256"] = [hashlib.sha256(path.read_bytes()).hexdigest() for path in binaries]
    print(json.dumps(result, indent=2))
