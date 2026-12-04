#!/usr/bin/env python3
"""Verify the old and new arco-graphd CLIs against a frozen, cited v2 graph.

python3 r08_approved_interop.py OLD_BINARY NEW_BINARY
Prints JSON and creates only temporary local Fjall vaults with synthetic data.
"""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

from fanout_queries import create_nodes, edge
from review_service import Server, configuration, require

FIXTURE = Path(__file__).resolve().parents[2] / "arco-doc/tests/fixtures/cited-native-v2.arcopack"


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def pack_command(binary, config, action, branch, path, extra, *, check=True):
    command = [binary, "cli", config, "writer", action, "v", str(branch), path, extra]
    return subprocess.run(command, capture_output=True, text=True, check=check)


def restore(binary, config, path, mapping):
    return json.loads(pack_command(binary, config, "restore", 0, path, mapping).stdout)["branch"]


def export(binary, config, branch, path):
    pack_command(binary, config, "export", branch, path, "native-fixture")
    return json.loads(path.read_bytes())


def verify(old, new, root):
    configs = []
    for role in ("producer", "v2-reader", "v3-reader"):
        directory = root / role
        directory.mkdir()
        configs.append(configuration(directory))
    producer, old_reader, new_reader = configs
    mapping = root / "scopes.json"
    mapping.write_text('{"scopes":{}}', encoding="utf-8")

    branch = restore(new, producer, FIXTURE, mapping)
    v2_file = root / "v2.arcopack"
    v2 = export(new, producer, branch, v2_file)
    require(v2_file.read_bytes() == FIXTURE.read_bytes(), "byte-identical legacy export")
    old_branch = restore(old, old_reader, v2_file, mapping)
    old_readback = root / "old-readback.arcopack"
    export(old, old_reader, old_branch, old_readback)
    require(old_readback.read_bytes() == FIXTURE.read_bytes(), "old reader retained v2 evidence")

    ordinary = edge(2, 3, "uses")
    with Server(new, producer) as writer:
        for relation in ({**ordinary, "status": "Approved", "confidence": 92}, ordinary):
            writer.call("graph_put_batch", branch=branch, batch={"nodes": [], "edges": [relation]})
    # Each CLI call reopens the vault after the writer exits.
    v3_file = root / "approved.arcopack"
    approved = export(new, producer, branch, v3_file)
    require(approved["schema"] == "arco.snapshot.v3", "metadata schema")
    with Server(old, old_reader) as reader:
        before = reader.call("branch_control", action="list")
    rejected = pack_command(old, old_reader, "restore", 0, v3_file, mapping, check=False)
    require(rejected.returncode != 0 and "properties" in rejected.stderr, "old reader rejected v3 metadata")
    with Server(old, old_reader) as reader:
        after = reader.call("branch_control", action="list")
    require(after == before, "old reader created no staging branch")

    # Also exercise a vault with a native approval written by the old service.
    reverse = edge(3, 2, "reverse")
    with Server(old, old_reader) as writer:
        writer.call("graph_put_batch", branch=old_branch, batch={"nodes": [], "edges": [
            {**reverse, "status": "Approved", "confidence": 92}]})
    with Server(new, old_reader) as writer:
        writer.call("graph_put_batch", branch=old_branch, batch={"nodes": [], "edges": [reverse]})
        upgraded = writer.call("graph_get_edge", branch=old_branch, source=3,
                               predicate="reverse", target=2)["edge"]
        require((upgraded["status"], upgraded["confidence"]) == ("Approved", 92), "existing vault upgrade")

    with Server(new, new_reader) as writer:
        create_nodes(writer, 1, "preexisting")
    destination_branch = restore(new, new_reader, v3_file, mapping)
    readback = export(new, new_reader, destination_branch, root / "readback.arcopack")
    require(readback["schema"] == "arco.snapshot.v3", "restored metadata schema")
    relation = next(item for item in readback["edges"] if item["predicate"] == "uses")
    doc, lines = relation["citation"]
    require([doc, relation["source"], relation["target"]] == [2, 3, 4], "UID remapping")
    require(lines == {"first": 1, "last": 1}, "cited range")
    with Server(new, new_reader) as reader:
        props = reader.call("graph_get_edge", branch=destination_branch, source=3,
                            predicate="uses", target=4)["edge"]
        require(props["status"] == "Approved" and props["confidence"] == 92, "approval survived replay and restore")
        for uid, expected in ((doc, b"Evidence\r\n"), (3, b"One"), (4, b"Two")):
            data = reader.call("get_raw_blob", branch=destination_branch, uid=uid)["bytes"]
            require(bytes(data) == expected, "restored original bytes")
    return {
        "baseline_binary_sha256": sha(old), "candidate_binary_sha256": sha(new),
        "fixture_sha256": sha(FIXTURE), "candidate_v2_sha256": sha(v2_file),
        "old_reader_v2_sha256": sha(old_readback), "legacy_schema": v2["schema"],
        "old_vault_after_upgrade_replay": [upgraded["status"], upgraded["confidence"]],
        "approved_schema": approved["schema"], "approved_pack_sha256": sha(v3_file),
        "old_reader_v3": {"exit_code": rejected.returncode, "error": rejected.stderr.strip(),
                          "branches_before": len(before), "branches_after": len(after)},
        "restored_status": props["status"], "restored_confidence": props["confidence"],
        "restored_document_source_target": [doc, relation["source"], relation["target"]],
        "restored_lines": lines, "originals_verified": ["Evidence\r\n", "One", "Two"],
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        print(json.dumps(verify(args.baseline.resolve(strict=True), args.candidate.resolve(strict=True),
                                Path(work)), indent=2))
