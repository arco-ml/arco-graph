"""Riproduce tre comportamenti del servizio su vault Fjall sintetici e temporanei, via MCP stdio.

1. Una tripla scritta come Approved/92 e riscritta senza metadati torna Extracted/100.
2. La stessa tripla approvata su padre e figlio, con proprieta' identiche, blocca il merge.
3. L'export della vista riesce con un arco predefinito e viene rifiutato con un arco Approved.

Compilare prima il servizio: cargo build --locked --release -p arco-graphd
Uso: python r08_approvazione_merge_export.py <percorso di arco-graphd>
"""
import hashlib
import json
import platform
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[4]
sys.dont_write_bytecode = True
sys.path.insert(0, str(ROOT / "crates/arco-bench/scripts"))
from review_service import Server, configuration, node  # noqa: E402


def props(server, source, target, **view):
    edge = server.call("graph_get_edge", source=source, predicate="dipende", target=target, **view)["edge"]
    return None if edge is None else {key: edge[key] for key in ("status", "confidence", "weight_cost")}


def attempt(action):
    try:
        return {"ok": action()}
    except RuntimeError as error:
        return {"error": str(error)}


def export(binary, config, directory, name):
    run = subprocess.run(
        [binary, "cli", str(config), "writer", "export", "v", "0", str(Path(directory) / name), "prova"],
        capture_output=True, text=True, encoding="utf-8",
    )
    return {"exit": run.returncode, "stdout": run.stdout.strip(), "stderr": run.stderr.strip()[-300:]}


def main():
    binary = str(Path(sys.argv[1]).resolve(strict=True))
    out = {}
    with tempfile.TemporaryDirectory(prefix="arco-r08-approvazione-") as directory:
        config = configuration(directory)
        with Server(binary, config) as writer:
            a, b, c = writer.call("graph_put_batch", batch={
                "nodes": [node("doc", "a"), node("doc", "b"), node("doc", "c")], "edges": []})["nodes"]
            bare = {"source": {"Existing": a}, "predicate": "dipende", "target": {"Existing": b}}
            approved = {**bare, "status": "Approved", "confidence": 92}

            # I due fork nascono prima dell'arco e hanno la stessa politica di main.
            child = writer.call("branch_control", action="fork", branch=0, name="figlio",
                                premise="stessa tripla approvata")["branch_id"]
            control = writer.call("branch_control", action="fork", branch=0, name="controllo",
                                  premise="arco diverso")["branch_id"]

            writer.call("graph_put_batch", batch={"nodes": [], "edges": [approved]})
            time.sleep(0.05)
            writer.call("graph_put_batch", branch=child, batch={"nodes": [], "edges": [approved]})
            out["parent_after_approval"] = props(writer, a, b)
            out["child_after_approval"] = props(writer, a, b, branch=child)

            # Controllo: un figlio che scrive un arco diverso si unisce senza conflitto.
            writer.call("graph_put_batch", branch=control, batch={"nodes": [], "edges": [
                {"source": {"Existing": a}, "predicate": "dipende", "target": {"Existing": c}}]})
            out["merge_control_different_edge"] = attempt(
                lambda: writer.call("branch_control", action="merge", branch=control))
            out["merge_same_approved_triple"] = attempt(
                lambda: writer.call("branch_control", action="merge", branch=child))

            # Replay ordinario: stessa tripla, nessun metadato.
            writer.call("graph_put_batch", batch={"nodes": [], "edges": [bare]})
            out["parent_after_replay_without_metadata"] = props(writer, a, b)

        out["export_with_default_edge"] = export(binary, config, directory, "predefinito.arcopack")
        with Server(binary, config) as writer:
            writer.call("graph_put_batch", batch={"nodes": [], "edges": [approved]})
            out["parent_after_restoring_approval"] = props(writer, a, b)
        out["export_with_approved_edge"] = export(binary, config, directory, "approvato.arcopack")

    print(json.dumps({
        "platform": platform.platform(),
        "binary_sha256": hashlib.sha256(Path(binary).read_bytes()).hexdigest(),
        "script_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        "results": out,
    }, indent=2, ensure_ascii=False))


if __name__ == "__main__":
    main()
