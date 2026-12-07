#!/usr/bin/env python3
"""Archive a real mailbox export in Arco Graph and measure import and replay.

Input is an archive folder with messages/xx/<sha>.eml, a <sha>.json Graph metadata file
beside each message, folders.json and archive-status.json (State "complete").

  python mail_archive.py extract ARCHIVE WORK [--workers N] [--limit N] [--attachment-files]
  python mail_archive.py screen WORK            (Windows, after extract --attachment-files)
  python mail_archive.py import WORK BINARY [--replay]

extract writes WORK/documents.jsonl (one normalized document per message, keys relative to
ARCHIVE), WORK/extract-report.json and WORK/extract-failures.jsonl. import mounts a Fjall
vault under WORK/vault and writes WORK/import-report.json. Every run also writes a log in
the log root (ARCO_LOG_ROOT, default C:/_dev/_log/arco-ken).

With --attachment-files every attachment becomes one document per distinct content, key
allegati/<sha256>, whose original is the decoded file saved once under WORK/allegati/ (the
document carries "original_file", relative to WORK) and whose passages are the extracted text.
The mail links it with ha_allegato and names it with ha_nome; the attachment document itself
does not depend on the mail, so the same file received many times is imported once. Import
it with mail_originals.py --layout attachments.

screen asks Windows Defender about the decoded attachments: files it removed, its recorded
detections under WORK/allegati and a folder scan without remediation. A flagged attachment keeps
its document (type, sha256, text if any) with an esito_antivirus claim, but loses original_file:
its bytes stay only inside the .eml of the archive. Flagged files left in WORK are deleted.

Tested with Python 3.11.9, pypdf 6.14.2, python-docx 1.2.0, openpyxl 3.1.5, bs4 4.13.4.
"""
import argparse
from concurrent.futures import ProcessPoolExecutor
from datetime import datetime
import email
import email.policy
import hashlib
import io
import json
import os
from pathlib import Path
import re
import sys
import time
import traceback

sys.path.insert(0, str(Path(__file__).resolve().parent))
from review_service import Server, require  # noqa: E402

WORDS_PER_LINE = 24
LINES_PER_SEGMENT = 8
MAX_ATTACHMENT_CHARS = 200_000
MAX_SHEET_CELLS = 20_000
MSG_ID = re.compile(r"<([^<>\s]+)>")
ADDRESS = re.compile(r"[^@\s<>\"']+@[^@\s<>\"']+")


def log_dir():
    root = Path(os.environ.get("ARCO_LOG_ROOT", "C:/_dev/_log/arco-ken"))
    path = root / ("mail-archive-" + datetime.now().strftime("%Y%m%d-%H%M%S"))
    path.mkdir(parents=True, exist_ok=True)
    return path


class Log:
    def __init__(self, name):
        self.dir = log_dir()
        self.file = open(self.dir / f"{name}.log", "a", encoding="utf-8")

    def __call__(self, *parts):
        line = datetime.now().strftime("%H:%M:%S ") + " ".join(str(p) for p in parts)
        print(line, flush=True)
        self.file.write(line + "\n")
        self.file.flush()


def read_json(path):
    return json.loads(Path(path).read_text(encoding="utf-8"))


# ---------------------------------------------------------------- extraction

def folder_paths(archive):
    folders = read_json(archive / "folders.json")
    by_id = {f["SourceId"]: f for f in folders}
    paths = {}
    for f in folders:
        parts, cur, seen = [], f, set()
        while cur and cur["SourceId"] not in seen:
            seen.add(cur["SourceId"])
            parts.append(cur["DisplayName"])
            cur = by_id.get(cur.get("ParentSourceId"))
        paths[f["SourceId"]] = "/".join(reversed(parts))
    return paths


def wrap(text):
    """Normalize to UTF-8 lines of at most WORDS_PER_LINE words, without blank runs."""
    lines, blank = [], False
    for raw in text.replace("\r\n", "\n").replace("\r", "\n").split("\n"):
        words = raw.split()
        if not words:
            if lines and not blank:
                lines.append("")
            blank = True
            continue
        blank = False
        for i in range(0, len(words), WORDS_PER_LINE):
            lines.append(" ".join(words[i:i + WORDS_PER_LINE]))
    while lines and not lines[-1]:
        lines.pop()
    return lines


def html_text(markup):
    from bs4 import BeautifulSoup
    soup = BeautifulSoup(markup, "html.parser")
    for tag in soup(["script", "style", "head"]):
        tag.decompose()
    return soup.get_text("\n")


def decode_part(part, stats):
    try:
        return part.get_content()
    except Exception:
        stats["charset_fallback"] = stats.get("charset_fallback", 0) + 1
        payload = part.get_payload(decode=True) or b""
        return payload.decode("utf-8", errors="replace")


def body_text(message, stats):
    plain = message.get_body(("plain",))
    if plain is not None:
        stats["body"] = "plain"
        return decode_part(plain, stats)
    html = message.get_body(("html",))
    if html is not None:
        stats["body"] = "html"
        return html_text(decode_part(html, stats))
    stats["body"] = "none"
    return ""


def attachment_text(name, ctype, payload, stats):
    """Return extracted text or None; record the extractor and any failure in stats."""
    lower = (name or "").lower()
    try:
        if ctype == "application/pdf" or lower.endswith(".pdf"):
            from pypdf import PdfReader
            reader = PdfReader(io.BytesIO(payload))
            if reader.is_encrypted:
                reader.decrypt("")
            return "\n".join((page.extract_text() or "") for page in reader.pages), "pdf"
        if lower.endswith(".docx") or "wordprocessingml" in ctype:
            import docx
            doc = docx.Document(io.BytesIO(payload))
            parts = [p.text for p in doc.paragraphs]
            for table in doc.tables:
                for row in table.rows:
                    parts.append(" | ".join(c.text for c in row.cells))
            return "\n".join(parts), "docx"
        if lower.endswith((".xlsx", ".xlsm")) or "spreadsheetml" in ctype:
            import openpyxl
            book = openpyxl.load_workbook(io.BytesIO(payload), read_only=True, data_only=True)
            rows, cells = [], 0
            for sheet in book.worksheets:
                rows.append(f"[{sheet.title}]")
                for row in sheet.iter_rows(values_only=True):
                    values = [str(v) for v in row if v is not None]
                    if values:
                        rows.append(" | ".join(values))
                        cells += len(values)
                    if cells >= MAX_SHEET_CELLS:
                        stats["sheet_truncated"] = stats.get("sheet_truncated", 0) + 1
                        break
            book.close()
            return "\n".join(rows), "xlsx"
        if ctype in ("text/plain", "text/csv", "text/calendar", "application/ics") or \
                lower.endswith((".txt", ".csv", ".ics")):
            return payload.decode("utf-8", errors="replace"), "text"
        if ctype == "text/html" or lower.endswith((".htm", ".html")):
            return html_text(payload.decode("utf-8", errors="replace")), "html"
        if ctype in ("text/xml", "application/xml") or lower.endswith(".xml"):
            return re.sub(r"<[^>]+>", " ", payload.decode("utf-8", errors="replace")), "xml"
    except Exception as exc:  # recorded, never silent
        stats.setdefault("attachment_errors", []).append(
            {"name": name, "type": ctype, "error": f"{type(exc).__name__}: {exc}"[:300]})
        return None, "error"
    return None, "skipped"


def addresses(value):
    return [a.lower().strip(".,;") for a in ADDRESS.findall(value or "")]


def graph_addresses(items):
    out = []
    for item in items or []:
        mail = (item.get("emailAddress") or {})
        if mail.get("address"):
            out.append((mail["address"].lower(), mail.get("name") or ""))
    return out


def ent(kind, name):
    return {"kind": kind, "name": name}


def save_file(files, digest, payload):
    path = files / digest[:2] / digest
    if not path.exists():
        path.parent.mkdir(parents=True, exist_ok=True)
        tmp = path.with_name(f"{digest}.{os.getpid()}.tmp")
        tmp.write_bytes(payload)
        os.replace(tmp, path)
    return f"allegati/{digest[:2]}/{digest}"


def extract_one(args):
    archive, meta_path, folders, files = args
    files = Path(files) if files else None
    archive = Path(archive)
    meta = read_json(meta_path)
    graph = meta["GraphMetadata"]
    key = meta["MimePath"].replace("\\", "/")
    raw = (archive / key).read_bytes()
    stats = {"key": key, "bytes": len(raw)}
    require(hashlib.sha256(raw).hexdigest() == meta["Sha256"], f"sha256 of {key}")
    message = email.message_from_bytes(raw, policy=email.policy.default)
    headers = {k.lower(): str(v) for k, v in message.raw_items()}

    mids = MSG_ID.findall(headers.get("message-id", "")) or MSG_ID.findall(
        graph.get("internetMessageId") or "")
    msg_name = mids[0] if mids else "graph:" + graph["id"]
    subject = graph.get("subject") or headers.get("subject") or "(senza oggetto)"
    folder = folders.get(graph.get("parentFolderId"), "(cartella sconosciuta)")
    received = graph.get("receivedDateTime") or graph.get("sentDateTime") or ""
    sender = graph_addresses([graph.get("from")]) or [(a, "") for a in addresses(headers.get("from"))[:1]]
    to = graph_addresses(graph.get("toRecipients"))
    cc = graph_addresses(graph.get("ccRecipients"))
    bcc = graph_addresses(graph.get("bccRecipients"))

    def show(people):
        return ", ".join(f"{n} <{a}>" if n else a for a, n in people)

    header_lines = [f"Oggetto: {subject}", f"Da: {show(sender)}", f"A: {show(to)}"]
    if cc:
        header_lines.append(f"Cc: {show(cc)}")
    if bcc:
        header_lines.append(f"Ccn: {show(bcc)}")
    header_lines += [f"Data: {received}", f"Cartella: {folder}", f"Message-ID: {msg_name}",
                     f"Archivio: {key} sha256 {meta['Sha256']}"]
    header_lines = [" ".join(l.split()) for l in header_lines]

    msg = ent("messaggio", msg_name)
    claims = []

    def claim(s, p, o, seg):
        claims.append({"subject": s, "predicate": p, "object": o, "segment": seg})

    for addr, name in sender:
        claim(ent("persona", addr), "ha_inviato", msg, 0)
    for predicate, people in (("inviato_a", to), ("in_copia", cc), ("in_ccn", bcc)):
        for addr, name in people:
            claim(msg, predicate, ent("persona", addr), 0)
    for addr, name in sender + to + cc + bcc:
        if name and name.lower() != addr:
            claim(ent("persona", addr), "si_chiama", ent("nome", " ".join(name.split())), 0)
        claim(ent("persona", addr), "nel_dominio", ent("dominio", addr.rsplit("@", 1)[-1]), 0)
    claim(msg, "in_cartella", ent("cartella", folder), 0)
    if received[:10]:
        claim(msg, "ricevuto_il", ent("giorno", received[:10]), 0)
    parents = MSG_ID.findall(headers.get("in-reply-to", ""))
    for parent in parents[:1]:
        claim(msg, "risponde_a", ent("messaggio", parent), 0)
    for ref in MSG_ID.findall(headers.get("references", "")):
        if ref not in parents[:1] and ref != msg_name:
            claim(msg, "cita_messaggio", ent("messaggio", ref), 0)
    thread_index = headers.get("thread-index", "").strip()
    if len(thread_index) >= 30:
        # The first 22 bytes (30 base64 chars) identify the Outlook conversation.
        claim(msg, "nella_conversazione", ent("conversazione", thread_index[:30]), 0)

    body_lines = wrap(body_text(message, stats))
    original = header_lines + [""]
    segments = [{"text": "\n".join(header_lines),
                 "location": {"Lines": {"first": 1, "last": len(header_lines)}}}]

    def add_block(lines):
        start = len(original) + 1
        original.extend(lines)
        pos = 0
        while pos < len(lines):
            while pos < len(lines) and not lines[pos]:
                pos += 1
            end = min(len(lines), pos + LINES_PER_SEGMENT)
            chunk = lines[pos:end]
            while chunk and not chunk[-1]:
                chunk.pop()
            if chunk:
                segments.append({"text": "\n".join(chunk), "location": {"Lines": {
                    "first": start + pos, "last": start + pos + len(chunk) - 1}}})
            pos = end
        return start

    add_block(body_lines)
    attachments, extra_docs = [], []
    for number, part in enumerate(message.iter_attachments(), 1):
        name = part.get_filename() or ""
        ctype = part.get_content_type()
        if ctype == "message/rfc822":
            inner = part.get_payload(0) if part.is_multipart() else None
            payload = inner.as_bytes() if inner is not None else (part.get_payload(decode=True) or b"")
        else:
            payload = part.get_payload(decode=True) or b""
        digest = hashlib.sha256(payload).hexdigest()
        info = {"name": name, "type": ctype, "bytes": len(payload), "sha256": digest}
        if ctype == "message/rfc822" and inner is not None:
            text, how = body_text(inner, {}), "rfc822"
            name = name or str(inner.get("subject", "messaggio inoltrato"))
        else:
            text, how = attachment_text(name, ctype, payload, stats)
        info["extractor"] = how
        if files:
            att = ent("allegato", digest)
        else:
            att = ent("allegato", digest[:16] + " " + (" ".join(name.split()) or ctype))
        seg = len(segments)
        label = " ".join(f"--- Allegato {number}: {name or '(senza nome)'} ({ctype}, {len(payload)} byte)".split())
        original.append("")
        add_block([label])
        claim(msg, "ha_allegato", att, seg)
        claim(att, "di_tipo", ent("formato", ctype), seg)
        if files:
            if name.strip():
                claim(att, "ha_nome", ent("nome_file", " ".join(name.split())), seg)
            text = text if text and text.strip() else ""
            if len(text) > MAX_ATTACHMENT_CHARS:
                text = text[:MAX_ATTACHMENT_CHARS]
                info["truncated"] = True
            info["chars"] = len(text)
            head = [f"Allegato {ctype}, {len(payload)} byte", f"sha256 {digest}"]
            doc = make_document(f"allegati/{digest}", f"Allegato {ctype} {digest[:12]}", head,
                                wrap(text) if text else [], [(att, "di_tipo", ent("formato", ctype))])
            doc["original_file"] = save_file(files, digest, payload)
            extra_docs.append(doc)
            info["documents"] = 1
        elif text and text.strip():
            if len(text) > MAX_ATTACHMENT_CHARS:
                text = text[:MAX_ATTACHMENT_CHARS]
                info["truncated"] = True
            info["chars"] = len(text)
            att_head = [label, f"Messaggio: {msg_name}", f"Oggetto: {' '.join(subject.split())}",
                        f"Archivio: {key} sha256 {meta['Sha256']}"]
            att_head = [" ".join(l.split()) for l in att_head]
            parts = split_lines(wrap(text), att_head)
            info["documents"] = len(parts)
            for k, lines in enumerate(parts, 1):
                suffix = f"#allegato/{number}" + (f"/parte/{k}" if len(parts) > 1 else "")
                title = (name or ctype) + (f" (parte {k}/{len(parts)})" if len(parts) > 1 else "")
                extra_docs.append(make_document(key + suffix, title, att_head, lines, [
                    (msg, "ha_allegato", att), (att, "di_tipo", ent("formato", ctype))]))
        attachments.append(info)
    stats["attachments"] = attachments
    main = make_document(key, subject, None, None, None, original=original, segments=segments,
                         claims=claims)
    docs = [main] + extra_docs
    stats["documents"] = len(docs)
    stats["segments"] = sum(len(d["segments"]) for d in docs)
    stats["claims"] = sum(len(d["claims"]) for d in docs)
    stats["chars"] = sum(len(d["original"]) for d in docs)
    stats["max_request_bytes"] = max(request_bytes(d) for d in docs)
    # With attachment files the importer sends originals as base64 under a larger limit.
    require(files or stats["max_request_bytes"] <= MAX_REQUEST_BYTES, f"request size of {key}")
    return docs, stats


MAX_REQUEST_BYTES = 2 * 1024 * 1024  # arco-graphd MAX_INPUT for one stdio/HTTP message
PART_BUDGET = 1536 * 1024


def request_bytes(doc):
    body = dict(doc, original=list(doc["original"].encode("utf-8")), ring="Public", scope=0)
    return len(json.dumps({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
        "name": "corpus_import", "arguments": {"vault": "v", "document": body}}},
        separators=(",", ":")).encode("utf-8"))


def segment_lines(lines, first_line):
    """Segments of up to LINES_PER_SEGMENT non-blank-bounded lines, numbered from first_line."""
    segments, pos = [], 0
    while pos < len(lines):
        while pos < len(lines) and not lines[pos]:
            pos += 1
        end = min(len(lines), pos + LINES_PER_SEGMENT)
        chunk = lines[pos:end]
        while chunk and not chunk[-1]:
            chunk.pop()
        if chunk:
            segments.append({"text": "\n".join(chunk), "location": {"Lines": {
                "first": first_line + pos, "last": first_line + pos + len(chunk) - 1}}})
        pos = end
    return segments


def make_document(key, title, head, lines, triples, original=None, segments=None, claims=None):
    if original is None:
        original = head + [""] + lines
        segments = [{"text": "\n".join(head), "location": {"Lines": {"first": 1, "last": len(head)}}}]
        segments += segment_lines(lines, len(head) + 2)
        claims = [{"subject": s, "predicate": p, "object": o, "segment": 0} for s, p, o in triples]
    return {"key": key, "title": " ".join((title or "").split())[:300] or "(senza titolo)",
            "original": "\n".join(original), "segments": segments, "claims": claims}


def split_lines(lines, head):
    """Split attachment lines so that each resulting document fits PART_BUDGET."""
    parts, pending = [], [lines]
    while pending:
        chunk = pending.pop(0)
        if len(chunk) > 1 and request_bytes(make_document("k" * 120, "t" * 120, head, chunk, [])) > PART_BUDGET:
            half = len(chunk) // 2
            pending[0:0] = [chunk[:half], chunk[half:]]
        else:
            parts.append(chunk)
    return parts


def safe_extract(args):
    start = time.perf_counter()
    try:
        doc, stats = extract_one(args)
        stats["ms"] = round((time.perf_counter() - start) * 1000, 1)
        return doc, stats, None
    except Exception as exc:
        return None, None, {"meta": str(args[1]), "error": f"{type(exc).__name__}: {exc}",
                            "trace": traceback.format_exc()[-1500:]}


def cmd_extract(p):
    log = Log("extract")
    archive = p.archive.resolve()
    status = read_json(archive / "archive-status.json")
    require(status.get("State") == "complete" and not status.get("Failures"), "archive complete")
    folders = folder_paths(archive)
    metas = sorted(archive.glob("messages/*/*.json"))
    require(len(metas) == status["Messages"], f"{len(metas)} metadata files vs {status['Messages']}")
    if p.limit:
        metas = metas[:p.limit]
    p.work.mkdir(parents=True, exist_ok=True)
    files = str((p.work / "allegati").resolve()) if p.attachment_files else None
    seen = set()
    log("extract", len(metas), "messages from", archive, "workers", p.workers,
        "attachment files", bool(files), "log", log.dir)
    start = time.perf_counter()
    totals = {"messages": 0, "failures": 0, "documents": 0, "segments": 0, "claims": 0, "chars": 0,
              "eml_bytes": 0, "body": {}, "extractors": {}, "attachments": 0,
              "attachment_errors": 0, "charset_fallback": 0, "truncated_attachments": 0,
              "attachment_documents": 0, "attachment_file_bytes": 0, "repeated_attachments": 0}
    slow = []
    with open(p.work / "documents.jsonl", "w", encoding="utf-8") as out, \
            open(p.work / "extract-failures.jsonl", "w", encoding="utf-8") as bad, \
            open(p.work / "extract-stats.jsonl", "w", encoding="utf-8") as per:
        with ProcessPoolExecutor(p.workers) as pool:
            jobs = ((str(archive), str(m), folders, files) for m in metas)
            for i, (doc, stats, failure) in enumerate(pool.map(safe_extract, jobs, chunksize=16), 1):
                if failure:
                    totals["failures"] += 1
                    bad.write(json.dumps(failure, ensure_ascii=False) + "\n")
                    log("FAIL", failure["meta"], failure["error"])
                    continue
                for one in doc:
                    if "original_file" in one:
                        if one["key"] in seen:  # same content already written by another mail
                            totals["repeated_attachments"] += 1
                            continue
                        seen.add(one["key"])
                        totals["attachment_documents"] += 1
                        totals["attachment_file_bytes"] += (p.work / one["original_file"]).stat().st_size
                    out.write(json.dumps(one, ensure_ascii=False) + "\n")
                per.write(json.dumps(stats, ensure_ascii=False) + "\n")
                totals["messages"] += 1
                totals["max_request_bytes"] = max(totals.get("max_request_bytes", 0),
                                                  stats["max_request_bytes"])
                for k in ("documents", "segments", "claims", "chars"):
                    totals[k] += stats[k]
                totals["eml_bytes"] += stats["bytes"]
                totals["body"][stats["body"]] = totals["body"].get(stats["body"], 0) + 1
                totals["charset_fallback"] += stats.get("charset_fallback", 0)
                totals["attachment_errors"] += len(stats.get("attachment_errors", []))
                for a in stats["attachments"]:
                    totals["attachments"] += 1
                    totals["extractors"][a["extractor"]] = totals["extractors"].get(a["extractor"], 0) + 1
                    totals["truncated_attachments"] += bool(a.get("truncated"))
                slow.append((stats["ms"], stats["key"]))
                if i % 1000 == 0:
                    log(f"{i}/{len(metas)}", f"{time.perf_counter() - start:.1f}s")
    slow.sort(reverse=True)
    totals["seconds"] = round(time.perf_counter() - start, 2)
    totals["slowest_ms"] = [{"ms": ms, "key": k} for ms, k in slow[:10]]
    totals["folders"] = len(folders)
    (p.work / "extract-report.json").write_text(json.dumps(totals, indent=2, ensure_ascii=False) + "\n",
                                               encoding="utf-8")
    log("done", json.dumps({k: v for k, v in totals.items() if k != "slowest_ms"}, ensure_ascii=False))


# ---------------------------------------------------------------- screen

DIGEST = re.compile(r"allegati[\\/][0-9a-f]{2}[\\/]([0-9a-f]{64})")


def defender():
    found = sorted(Path("C:/ProgramData/Microsoft/Windows Defender/Platform").glob("*/MpCmdRun.exe"))
    exe = found[-1] if found else Path(os.environ.get("ProgramFiles", "C:/Program Files"),
                                         "Windows Defender", "MpCmdRun.exe")
    require(exe.exists(), "MpCmdRun.exe of Windows Defender")
    return exe


def cmd_screen(p):
    import subprocess
    log = Log("screen")
    work = p.work.resolve()
    folder = work / "allegati"
    docs = [json.loads(line) for line in open(work / "documents.jsonl", encoding="utf-8")]
    files = {d["key"].split("/", 1)[1]: d for d in docs if "original_file" in d}
    reasons = {}
    for digest, d in files.items():
        if not (work / d["original_file"]).exists():
            reasons.setdefault(digest, []).append("file rimosso dall'antivirus")
    detections = subprocess.run(
        ["powershell", "-NoProfile", "-Command",
         "Get-MpThreatDetection | ForEach-Object { ($_.Resources -join ' ') + ' #' + $_.ThreatID }"],
        capture_output=True, text=True, encoding="utf-8", errors="replace").stdout
    target = str(folder).lower()
    for line in detections.splitlines():
        if target in line.lower().replace("file:_", ""):
            threat = line.rsplit("#", 1)[-1].strip()
            for digest in DIGEST.findall(line):
                if digest in files:
                    reasons.setdefault(digest, []).append(f"rilevato da Defender (ThreatID {threat})")
    start = time.perf_counter()
    scan = subprocess.run([str(defender()), "-Scan", "-ScanType", "3", "-File", str(folder),
                           "-DisableRemediation"], capture_output=True, text=True,
                          encoding="utf-8", errors="replace")
    (log.dir / "defender-scan.txt").write_text(scan.stdout + scan.stderr, encoding="utf-8")
    for digest in set(DIGEST.findall(scan.stdout)):
        if digest in files:
            reasons.setdefault(digest, []).append("scansione della cartella")
    for digest, why in reasons.items():
        d = files[digest]
        path = work / d.pop("original_file")
        if path.exists():
            path.unlink()
        why = sorted(set(why))
        line = "Esito antivirus: minaccia; file non conservato, originale solo nell'.eml dell'archivio"
        d["original"] += "\n" + line
        n = d["original"].count("\n") + 1
        d["segments"].append({"text": line, "location": {"Lines": {"first": n, "last": n}}})
        att = ent("allegato", digest)
        d["claims"].append({"subject": att, "predicate": "esito_antivirus",
                            "object": ent("esito", "minaccia"), "segment": len(d["segments"]) - 1})
        d["screen"] = why
    with open(work / "documents.jsonl.tmp", "w", encoding="utf-8") as out:
        for d in docs:
            out.write(json.dumps(d, ensure_ascii=False) + "\n")
    os.replace(work / "documents.jsonl.tmp", work / "documents.jsonl")
    report = {"attachment_files": len(files), "flagged": len(reasons),
              "scan_exit": scan.returncode, "scan_seconds": round(time.perf_counter() - start, 1),
              "flagged_detail": [{"sha256": k, "type": files[k]["segments"][0]["text"].split("\n")[0],
                                  "reasons": sorted(set(v))} for k, v in sorted(reasons.items())]}
    (work / "screen-report.json").write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n",
                                            encoding="utf-8")
    log("screen", json.dumps({k: v for k, v in report.items() if k != "flagged_detail"}),
        "detail", json.dumps(report["flagged_detail"], ensure_ascii=False))


# ---------------------------------------------------------------- import

def write_config(work, semantic=None):
    vault = {"path": "vault", "create": True, "durability": "buffer"}
    if semantic:
        vault["semantic"] = semantic
    config = work / "config.json"
    config.write_text(json.dumps({
        "vaults": {"v": vault},
        "sessions": {
            "writer": {"vaults": {"v": {"manage": True, "write": True,
                                        "context": {"max_ring": "Public", "allowed_scopes": []}}}},
            "reader": {"vaults": {"v": {}}},
        },
    }, indent=2), encoding="utf-8")
    return config


def documents(work):
    with open(work / "documents.jsonl", encoding="utf-8") as stream:
        for line in stream:
            doc = json.loads(line)
            doc["original"] = list(doc["original"].encode("utf-8"))
            doc.update({"ring": "Public", "scope": 0})
            yield doc


def dir_bytes(path):
    return sum(f.stat().st_size for f in Path(path).rglob("*") if f.is_file())


def run_import(server, work, log, label):
    start = time.perf_counter()
    written = claims = 0
    lat = []
    for i, doc in enumerate(documents(work), 1):
        t = time.perf_counter()
        try:
            r = server.call("corpus_import", document=doc)
        except Exception as exc:
            raise RuntimeError(f"{label} stopped at document {i} ({doc['key']}): {exc!r}") from exc
        lat.append((time.perf_counter() - t) * 1000)
        written += bool(r["written"])
        claims += r["claims"]
        if i % 2000 == 0:
            log(label, i, f"{time.perf_counter() - start:.1f}s", "written", written)
    lat.sort()
    n = len(lat)
    return {"documents": n, "written": written, "claims": claims,
            "seconds": round(time.perf_counter() - start, 2),
            "p50_ms": round(lat[n // 2], 2), "p95_ms": round(lat[int(n * .95)], 2),
            "max_ms": round(lat[-1], 2)}


def cmd_import(p):
    log = Log("import")
    work = p.work.resolve()
    require((work / "documents.jsonl").exists(), "documents.jsonl from extract")
    if (work / "vault").exists() and not p.replay:
        raise SystemExit("vault already exists: use --replay to reimport into it")
    config = write_config(work)
    binary = p.binary.resolve()
    report = {"binary": str(binary), "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest()}
    log("import into", work / "vault", "log", log.dir)
    with Server(str(binary), str(config)) as server:
        server.call("vault_mount")
        report["first" if not p.replay else "replay"] = run_import(server, work, log, "import")
        report["status_after"] = server.call("vault_status")
    report["vault_bytes"] = dir_bytes(work / "vault")
    if not p.replay:
        log("first import", json.dumps(report["first"]))
        with Server(str(binary), str(config)) as server:  # reopen, same order
            server.call("vault_mount")
            report["replay"] = run_import(server, work, log, "replay")
        report["vault_bytes_after_replay"] = dir_bytes(work / "vault")
    log("replay", json.dumps(report["replay"]))
    require(report["replay"]["written"] == 0, "replay writes nothing")
    name = "import-report.json" if not p.replay else "replay-report.json"
    (work / name).write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    log("vault bytes", report["vault_bytes"])


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="cmd", required=True)
    e = sub.add_parser("extract")
    e.add_argument("archive", type=Path)
    e.add_argument("work", type=Path)
    e.add_argument("--workers", type=int, default=max(1, (os.cpu_count() or 2) - 1))
    e.add_argument("--limit", type=int, default=0)
    e.add_argument("--attachment-files", action="store_true",
                   help="one document per distinct attachment, with the decoded file as original")
    sc = sub.add_parser("screen")
    sc.add_argument("work", type=Path)
    i = sub.add_parser("import")
    i.add_argument("work", type=Path)
    i.add_argument("binary", type=Path)
    i.add_argument("--replay", action="store_true")
    p = parser.parse_args()
    {"extract": cmd_extract, "screen": cmd_screen, "import": cmd_import}[p.cmd](p)


if __name__ == "__main__":
    main()
