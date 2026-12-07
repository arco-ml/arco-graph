#!/usr/bin/env python3
"""Import a mailbox with large originals, let arco-graphd pack them in the background, then check
every original read back from the vault byte for byte.

  python mail_originals.py ARCHIVE SOURCE_WORK WORK BINARY [--layout eml|attachments]
                           [--codec brotli] [--level 11] [--native-text-max 16384] [--limit N]

--layout eml (default): each mail document gets its .eml as original, checked against the archive.
--layout attachments: SOURCE_WORK comes from `mail_archive.py extract --attachment-files`; mails
keep their normalized text and each attachment document gets its decoded file as original,
checked against the sha256 in its key.

SOURCE_WORK is the work folder of `mail_archive.py extract` (documents.jsonl with segments and
claims). Mail documents get the .eml bytes as original (sent as original_base64); attachment
documents keep their extracted text. WORK holds the new vault, config.json and
originals-report.json. Segment lines then refer to the normalized text, not to .eml lines.
"""
import argparse
import base64
import hashlib
import json
from pathlib import Path
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
from review_service import Server  # noqa: E402
from mail_archive import Log, dir_bytes  # noqa: E402

MAX_REQUEST = 128 * 1024 * 1024


def write_config(work, codec, level, native_text_max):
    config = work / "config.json"
    config.write_text(json.dumps({
        "max_request_bytes": MAX_REQUEST,
        "vaults": {"v": {"path": "vault", "create": True, "durability": "buffer",
                         "native_text_max_bytes": native_text_max,
                         "originals_compression": {"codec": codec, "level": level}}},
        "sessions": {
            "writer": {"vaults": {"v": {"manage": True, "write": True,
                                        "context": {"max_ring": "Public", "allowed_scopes": []}}}},
            "reader": {"vaults": {"v": {}}},
        },
    }, indent=2), encoding="utf-8")
    return config


READ_RETRIES = []  # (path, error) of every failed read attempt, reported in originals-report.json


def read_bytes(path):
    """Read a file, retrying transient Windows errors on freshly written files (E11)."""
    for attempt in range(5):
        try:
            return path.read_bytes()
        except OSError as error:
            READ_RETRIES.append({"path": str(path), "attempt": attempt + 1, "error": repr(error)})
            if attempt == 4:
                raise
            time.sleep(0.5 * (attempt + 1))


def documents(archive, source, limit=0, layout="eml"):
    """Yield (document, checked, raw): checked documents are verified after packing."""
    with open(source / "documents.jsonl", encoding="utf-8") as stream:
        for n, line in enumerate(stream):
            if limit and n == limit:
                return
            doc = json.loads(line)
            if layout == "attachments":
                checked = "original_file" in doc
                raw = (read_bytes(source / doc.pop("original_file")) if checked
                       else doc["original"].encode("utf-8"))
            else:
                checked = "#allegato/" not in doc["key"]
                raw = (archive / doc["key"]).read_bytes() if checked else doc["original"].encode("utf-8")
            doc.pop("original")
            doc.update({"original_base64": base64.b64encode(raw).decode("ascii"),
                        "ring": "Public", "scope": 0})
            yield doc, checked, raw


def layout_key_hash(layout, key):
    """The sha256 named by an attachment key, so the check does not trust the local file alone."""
    return key.split("/", 1)[1] if layout == "attachments" else None


def pct(values, q):
    values = sorted(values)
    return round(values[min(len(values) - 1, int(len(values) * q))], 2) if values else None


def run_import(server, archive, source, log, label, limit, layout, uids=None):
    start, lat, written, raw_bytes = time.perf_counter(), [], 0, 0
    for i, (doc, checked, raw) in enumerate(documents(archive, source, limit, layout), 1):
        t = time.perf_counter()
        r = server.call("corpus_import", document=doc)
        lat.append((time.perf_counter() - t) * 1000)
        written += bool(r["written"])
        raw_bytes += len(raw)
        if uids is not None and checked:
            uids[doc["key"]] = (r["document"], hashlib.sha256(raw).hexdigest())
        if i % 2000 == 0:
            log(label, i, f"{time.perf_counter() - start:.1f}s", "written", written,
                "packed", server.call("vault_status")["originals"]["progress"]["packed"])
    return {"documents": len(lat), "written": written, "raw_bytes": raw_bytes,
            "seconds": round(time.perf_counter() - start, 2), "p50_ms": pct(lat, .5),
            "p95_ms": pct(lat, .95), "max_ms": pct(lat, 1)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("source", type=Path)
    parser.add_argument("work", type=Path)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--layout", choices=["eml", "attachments"], default="eml")
    parser.add_argument("--codec", default="brotli")
    parser.add_argument("--level", type=int, default=11)
    parser.add_argument("--limit", type=int, default=0, help="first N documents only")
    parser.add_argument("--native-text-max", type=int, default=16384,
                        help="originals above this size get no normalized text copy")
    p = parser.parse_args()
    archive, source, work = p.archive.resolve(), p.source.resolve(), p.work.resolve()
    if (work / "vault").exists():
        raise SystemExit("vault already exists in WORK")
    work.mkdir(parents=True, exist_ok=True)
    log = Log("originals")
    config = write_config(work, p.codec, p.level, p.native_text_max)
    binary = str(p.binary.resolve())
    report = {"layout": p.layout, "codec": p.codec, "level": p.level,
              "native_text_max_bytes": p.native_text_max,
              "binary_sha256": hashlib.sha256(Path(binary).read_bytes()).hexdigest()}
    log("vault", work / "vault", "codec", p.codec, p.level, "log", log.dir)
    uids = {}
    with Server(binary, str(config)) as server:
        server.call("vault_mount")
        report["import"] = run_import(server, archive, source, log, "import", p.limit, p.layout, uids)
        log("import", json.dumps(report["import"]))
        report["vault_bytes_after_import"] = dir_bytes(work / "vault")
        # Packing continues in the background; follow it until no LZ4 original is left: two
        # readings more than one idle period (5 s) apart, both done and with the same count.
        start, timeline = time.perf_counter(), []
        while True:
            status = server.call("vault_status")
            progress = status["originals"]["progress"]
            timeline.append({"s": round(time.perf_counter() - start, 1), **progress,
                             "disk_bytes": status["disk_bytes"]})
            if len(timeline) % 6 == 1:
                log("packing", json.dumps(timeline[-1]))
            if (len(timeline) > 1 and progress["done"] and timeline[-2]["done"]
                    and progress["packed"] == timeline[-2]["packed"] and progress["error"] is None):
                break
            time.sleep(10)
        report["packing_after_import_s"] = timeline[-1]["s"]
        report["packing"] = timeline[-1]
        report["timeline"] = timeline
        server.call("vault_unmount")
    report["vault_bytes_after_packing"] = dir_bytes(work / "vault")
    log("packing", json.dumps(report["packing"]), "vault bytes", report["vault_bytes_after_packing"])

    # Every .eml read back through the reader session matches the archive byte for byte.
    with Server(binary, str(config), "reader") as reader:
        start, lat, wrong = time.perf_counter(), [], []
        for i, (key, (uid, want)) in enumerate(uids.items(), 1):
            t = time.perf_counter()
            blob = reader.call("get_raw_blob", uid=uid)
            lat.append((time.perf_counter() - t) * 1000)
            got = hashlib.sha256(bytes(blob["bytes"])).hexdigest()
            if layout_key_hash(p.layout, key) not in (None, want) or got != want:
                wrong.append(key)
            if i % 2000 == 0:
                log("verify", i, "wrong", len(wrong))
        report["verify"] = {"checked": len(uids), "wrong": len(wrong), "examples": wrong[:5],
                            "seconds": round(time.perf_counter() - start, 1),
                            "p50_ms": pct(lat, .5), "p99_ms": pct(lat, .99), "max_ms": pct(lat, 1)}
    log("verify", json.dumps(report["verify"]))

    with Server(binary, str(config)) as server:  # reopen: identical originals write nothing
        server.call("vault_mount")
        report["replay"] = run_import(server, archive, source, log, "replay", p.limit, p.layout)
    log("replay", json.dumps(report["replay"]))
    report["vault_bytes_final"] = dir_bytes(work / "vault")
    report["read_retries"] = READ_RETRIES
    (work / "originals-report.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    if report["verify"]["wrong"] or report["replay"]["written"]:
        raise SystemExit("verification failed")


if __name__ == "__main__":
    main()
