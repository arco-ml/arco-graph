#!/usr/bin/env python3
"""Prepare the original OJ editions of the AI Act and GDPR in English and Italian.

Usage: python3 eurlex_corpus.py OUTPUT_DIR [--offline]
The four pinned XHTML documents, articles.json and manifest.json stay in OUTPUT_DIR.
Extraction includes the numbered articles, excluding recitals and annexes.
"""
import argparse
import hashlib
import json
import re
import tempfile
import xml.etree.ElementTree as ET
from pathlib import Path
from urllib.request import urlopen


CELLAR = "https://publications.europa.eu/resource/cellar/"
ACTS = {
    "ai-act": ("32024R1689", "dc8116a1-3fe6-11ef-865a-01aa75ed71a1", 113, 3, 68),
    "gdpr": ("32016R0679", "3e485e15-11bd-11e6-ba9a-01aa75ed71a1", 99, 4, 26),
}
EDITIONS = {
    ("ai-act", "en"): ("0006.03", "8f0b656302f9864cc87e040c371f209a9d65ae1a6cecc25ca5eb737e872d721a"),
    ("ai-act", "it"): ("0013.03", "ba2ca075faa2ccfc19c57185692771db11319ecc3b4e5bb067a90f63aa8b2c86"),
    ("gdpr", "en"): ("0006.03", "962539af03738bf552319ff4ce42d69e5f95a576307c4dfed7bf87e81b646b9d"),
    ("gdpr", "it"): ("0013.03", "52dbf00e8092bbff225158d1ce09ed3e4a6d2712f2bb9d5c6bfdf1d1b61b9f0a"),
}
LIST_MARK = re.compile(r"(?:\(?[0-9A-Za-z]+\)|[–—])")
POINT = re.compile(r"\(?(\d+)\)\s+(.+)", re.DOTALL)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def write_atomic(path, data):
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as handle:
        temp = Path(handle.name)
    try:
        temp.write_bytes(data)
        temp.replace(path)
    finally:
        temp.unlink(missing_ok=True)


def original(path, url, expected, offline):
    cached = path.is_file()
    if cached:
        data = path.read_bytes()
    elif offline:
        raise FileNotFoundError(f"source unavailable offline: {path}")
    else:
        with urlopen(url, timeout=60) as response:
            data = response.read()
    if digest(data) != expected:
        raise ValueError(f"unexpected SHA-256 for {path.name}: {digest(data)}")
    if not cached:
        write_atomic(path, data)
    return data


def normalized(element):
    return " ".join("".join(element.itertext()).split())


def body_lines(article):
    # OJ XHTML often sets a list label and its content in separate table cells.
    lines = []
    prefix = ""
    for para in article.findall(".//{*}p"):
        if para.get("class") in ("oj-ti-art", "oj-sti-art"):
            continue
        line = normalized(para)
        if not line:
            continue
        if LIST_MARK.fullmatch(line):
            prefix += line + " "
        else:
            lines.append(prefix + line)
            prefix = ""
    if prefix:
        raise ValueError(f"dangling list marker in {article.get('id')}")
    return lines


def definition_points(lines, expected):
    points = {}
    key = None
    for line in lines:
        match = POINT.fullmatch(line)
        if match:
            key, body = match.groups()
            if key != str(len(points) + 1):
                raise ValueError(f"unexpected definition point {key}")
            points[key] = body
        elif key is not None:
            points[key] += "\n" + line
    if len(points) != expected:
        raise ValueError(f"expected {expected} definitions, found {len(points)}")
    return points


def extract(data, act, lang, url):
    _, _, count, definitions_article, point_count = ACTS[act]
    root = ET.fromstring(data)
    rows = []
    for article in root.findall(".//{*}div[@class='eli-subdivision']"):
        anchor = article.get("id", "")
        match = re.fullmatch(r"art_(\d+)", anchor)
        if not match:
            continue
        number = int(match[1])
        title = article.find("./{*}div[@class='eli-title']/{*}p")
        lines = body_lines(article)
        if number != len(rows) + 1 or title is None or not normalized(title) or not lines:
            raise ValueError(f"incomplete article at {url}#{anchor}")
        row = {"act": act, "article": number, "lang": lang, "title": normalized(title),
               "text": "\n".join(lines), "url": f"{url}#{anchor}"}
        if number == definitions_article:
            row["points"] = definition_points(lines, point_count)
        rows.append(row)
    if len(rows) != count:
        raise ValueError(f"expected {count} articles in {url}, found {len(rows)}")
    return rows


def json_bytes(value):
    return (json.dumps(value, ensure_ascii=False, indent=2) + "\n").encode("utf-8")


def prepare(directory, offline):
    directory.mkdir(parents=True, exist_ok=True)
    articles, sources = [], []
    for (act, lang), (edition, sha256) in EDITIONS.items():
        celex, cellar_id, *_ = ACTS[act]
        url = f"{CELLAR}{cellar_id}.{edition}/DOC_1"
        path = directory / f"{act}-{lang}.xhtml"
        data = original(path, url, sha256, offline)
        rows = extract(data, act, lang, url)
        articles.extend(rows)
        sources.append({"act": act, "lang": lang, "celex": celex, "url": url,
                        "file": path.name, "sha256": sha256, "articles": len(rows)})
    output = json_bytes(articles)
    manifest = {"edition": "Original Official Journal", "unit": "numbered article",
                "sources": sources, "article_versions": len(articles),
                "articles_sha256": digest(output)}
    write_atomic(directory / "articles.json", output)
    write_atomic(directory / "manifest.json", json_bytes(manifest))
    return manifest


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--offline", action="store_true")
    args = parser.parse_args()
    print(json.dumps(prepare(args.directory, args.offline), indent=2))
