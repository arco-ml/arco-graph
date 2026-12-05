"""Verify checkpoint relocation and invalidation on a disposable Fjall vault with local E5.

Pass the same release binary, E5-base checkpoint and POSIX probe interpreter as
r08_persistent_reopen.py. Only temporary JSON copies change. Weights are read-only inputs.
"""
import argparse
import json
from pathlib import Path
import shutil
import tempfile

from r08_knowledge_eurlex import BANK, import_passages, sha256
from r08_manual_encoder import Probe, digest
from r08_persistent_reopen import ask, expected_encodes, response_hash
from review_service import Server, configuration, require


QUESTION = "Quale manuale descrive la riparazione?"
PUBLIC = {"inspection": "Inspect the gasket before starting the pump.",
          "repair": "Replace the leaking seal with a new gasket.",
          "another-inspection": "Inspect the gasket before starting the pump."}


def checkpoint(source, destination, manifest):
    destination.mkdir()
    for name in manifest:
        if name == "model.safetensors":
            (destination / name).symlink_to(source / name)
        else:
            shutil.copyfile(source / name, destination / name)


def run(binary, python, model):
    pinned = json.loads((BANK / "protocol.json").read_bytes())["models"]["base"]
    files = pinned["files_sha256"]
    require(all(sha256(model / name) == expected for name, expected in files.items()),
            "input is the frozen E5-base checkpoint")
    with tempfile.TemporaryDirectory(prefix="arco-e5-checkpoint-identity-") as directory:
        root = Path(directory)
        probe = Probe(root, python, False)
        original, moved = root / "model-a", root / "model-b"
        checkpoint(model, original, files)
        checkpoint(model, moved, files)
        config = configuration(directory)
        settings = json.loads(config.read_bytes())
        with Server(binary, config) as writer:
            import_passages(writer, PUBLIC)
            branch = writer.call("branch_control", action="fork", branch=0, name="restricted",
                                 premise="private synthetic annex", policy={"ring": "Secret", "scopes": [2]})
            secret_text = "Synthetic annex with the restricted inspection details."
            receipt = writer.call("corpus_import", branch=branch["branch_id"], document={
                "key": "annex", "title": "Synthetic annex", "original": list(secret_text.encode()),
                "ring": "Secret", "scope": 2, "claims": [],
                "segments": [{"location": {"Lines": {"first": 1, "last": 1}}, "text": secret_text}],
            })
            require(receipt["written"], "restricted document present in vault")
        require(not probe.drain(), "imports did not invoke the encoder")
        tokenizer = moved / "tokenizer_config.json"
        initial = tokenizer.read_bytes()
        modified = initial + b"\n "
        require(json.loads(initial) == json.loads(modified), "same tokenizer JSON meaning")
        keys = set(map(digest, PUBLIC.values()))
        results = []
        first_response = None
        for label, path, expected in (("initial", original, keys), ("relocated", moved, []),
                                      ("modified", moved, keys), ("restored", moved, [])):
            if label == "modified":
                tokenizer.write_bytes(modified)
            elif label == "restored":
                tokenizer.write_bytes(initial)
            settings["vaults"]["v"]["semantic"] = {"python": str(probe.executable), "model": str(path),
                                                   "persistent_cache": True}
            config.write_text(json.dumps(settings))
            with Server(binary, config, "reader") as reader:
                response, elapsed = ask(reader, QUESTION)
                counts = expected_encodes(probe.drain(), expected, [QUESTION])
            require(len(counts["model_load_ms"]) == 1, "one fresh worker per checkpoint")
            require(sorted(hit["key"] for hit in response["hits"]) == sorted(PUBLIC), "all public occurrences")
            for hit in response["hits"]:
                require(hit["excerpt"] == PUBLIC[hit["key"]], "excerpt matches authorized original")
            if first_response is None:
                first_response = response
            require(response == first_response, "same complete scores, order, citations and revision")
            results.append({"case": label, "checkpoint": path.name, "first_query_ms": elapsed,
                            "tokenizer_config_sha256": sha256(path / "tokenizer_config.json"),
                            "complete_response_sha256": response_hash(response), **counts})
        require(sha256(model / "tokenizer_config.json") == files["tokenizer_config.json"],
                "frozen source tokenizer config is intact")
        return {"binary_sha256": sha256(binary), "source_model": pinned, "protocol": "E5-base local CPU; "
                "four fresh MCP reader processes, one temporary Buffer vault, two distinct visible texts, "
                "three public occurrences and one restricted occurrence; only the private JSON copy changes.",
                "cases": results}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--python", type=Path, required=True)
    parser.add_argument("--model", type=Path, required=True)
    args = parser.parse_args()
    print(json.dumps(run(args.binary.resolve(strict=True), args.python.absolute(),
                         args.model.resolve(strict=True)), indent=2, ensure_ascii=False))


if __name__ == "__main__":
    main()
