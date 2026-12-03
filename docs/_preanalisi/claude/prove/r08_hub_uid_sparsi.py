"""Hub con 40.000 archi entranti in 10.000 commit da 4, su vault Fjall temporanei via MCP stdio.

Confronta i byte logici della lista inversa quando gli identificativi delle sorgenti sono
consecutivi (distanza 1, il caso di docs/_preanalisi/codex/prove/r08_hub_piccoli_commit.py)
e quando sono sparsi fra altri nodi (distanza 17: meno di 4.096 sorgenti per blocco da 65.536).

Il modello accanto alla misura assume: un valore per commit; ogni ottavo commit una copia
completa della lista; per ogni blocco da 65.536 identificativi, 2 byte per elemento fino a
4.096 elementi e 8.192 byte oltre. Non conta le intestazioni.

Compilare il servizio (cargo build --locked --release -p arco-graphd) e il contatore
docs/_preanalisi/codex/prove/r08_payload_inverso.rs come indicato in r08_hub_piccoli_commit.py.
Uso: python r08_hub_uid_sparsi.py <arco-graphd> <contatore> [distanza ...]
"""
import hashlib
import json
import math
import platform
import subprocess
import sys
import tempfile
import time
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[4]
sys.dont_write_bytecode = True
sys.path.insert(0, str(ROOT / "crates/arco-bench/scripts"))
from review_service import Server, configuration, node  # noqa: E402

TOTAL, PER_COMMIT, CHECKPOINT_EVERY = 40_000, 4, 8


def percentile(values, p):
    ordered = sorted(values)
    return round(ordered[math.ceil(len(ordered) * p / 100) - 1], 4)


def model_bytes(sources):
    total, chunks = 0, Counter()
    for commit, offset in enumerate(range(0, len(sources), PER_COMMIT), start=1):
        added = sources[offset:offset + PER_COMMIT]
        chunks.update(uid >> 16 for uid in added)
        if commit % CHECKPOINT_EVERY:
            total += 2 * len(added)
        else:
            total += sum(2 * count if count <= 4096 else 8192 for count in chunks.values())
    return total


def trial(binary, counter, spacing):
    with tempfile.TemporaryDirectory(prefix="arco-r08-hub-sparso-") as directory:
        config = configuration(directory)
        sources, latencies = [], []
        with Server(binary, config) as writer:
            target = writer.call("graph_put_batch", batch={"nodes": [node("target", "t")], "edges": []})["nodes"][0]
            group = max(1, 800 // spacing)
            while len(sources) < TOTAL:
                nodes = []
                for _ in range(min(group, TOTAL - len(sources))):
                    nodes.append(node("source", "s"))
                    nodes.extend(node("filler", "f") for _ in range(spacing - 1))
                uids = writer.call("graph_put_batch", batch={"nodes": nodes, "edges": []})["nodes"]
                sources.extend(uids[::spacing])
            assert len(set(sources)) == TOTAL and sources == sorted(sources), "distinct ordered sources"
            for offset in range(0, TOTAL, PER_COMMIT):
                edges = [{"source": {"Existing": uid}, "predicate": "points_to", "target": {"Existing": target}}
                         for uid in sources[offset:offset + PER_COMMIT]]
                start = time.perf_counter_ns()
                writer.call("graph_put_batch", batch={"nodes": [], "edges": edges})
                latencies.append((time.perf_counter_ns() - start) / 1e6)
        with Server(binary, config, "reader") as reader:
            reply = reader.call("graph_traverse", uid=target, predicate="points_to", hops=1, direction="Reverse")
            assert reply["uids"] == sources, "reverse traversal returns every source in order"
        rows, key_bytes, value_bytes = map(int, subprocess.check_output(
            [counter, str(Path(directory) / "vault"), str(target)], text=True).split())
        assert rows == TOTAL // PER_COMMIT, "one reverse posting version per commit"
        per_chunk = Counter(uid >> 16 for uid in sources)
        return {
            "source_spacing": spacing,
            "source_uid_range": [sources[0], sources[-1]],
            "chunks_of_65536": len(per_chunk),
            "max_sources_per_chunk": max(per_chunk.values()),
            "hub_reverse_posting": {"versions": rows, "key_bytes": key_bytes, "value_bytes": value_bytes},
            "model_value_bytes": model_bytes(sources),
            "commit_ms": {"p50": percentile(latencies, 50), "p95": percentile(latencies, 95),
                          "p99": percentile(latencies, 99), "sum": round(sum(latencies), 1)},
        }


def main():
    binary = str(Path(sys.argv[1]).resolve(strict=True))
    counter = str(Path(sys.argv[2]).resolve(strict=True))
    spacings = [int(value) for value in sys.argv[3:]] or [1, 17]
    trials = [trial(binary, counter, spacing) for spacing in spacings]
    print(json.dumps({
        "platform": platform.platform(),
        "binary_sha256": hashlib.sha256(Path(binary).read_bytes()).hexdigest(),
        "script_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
        "persist_mode": "Buffer", "transport": "MCP stdio",
        "trials": trials,
    }, indent=2))


if __name__ == "__main__":
    main()
