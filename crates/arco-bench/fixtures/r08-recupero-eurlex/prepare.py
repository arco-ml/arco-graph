"""Rebuild passages.json from the two pinned original Official Journal English XHTML files."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import xml.etree.ElementTree as ET

SOURCES = {
    "ai-act": ("dc8116a1-3fe6-11ef-865a-01aa75ed71a1", 113,
               "8f0b656302f9864cc87e040c371f209a9d65ae1a6cecc25ca5eb737e872d721a"),
    "gdpr": ("3e485e15-11bd-11e6-ba9a-01aa75ed71a1", 99,
             "962539af03738bf552319ff4ce42d69e5f95a576307c4dfed7bf87e81b646b9d"),
}


def passages(directory):
    for act, (cellar, count, digest) in SOURCES.items():
        path = directory / f"{act}-en.xhtml"
        url = f"https://publications.europa.eu/resource/cellar/{cellar}.0006.03/DOC_1"
        if not path.is_file() or hashlib.sha256(path.read_bytes()).hexdigest() != digest:
            raise ValueError(f"expected {path} (SHA-256 {digest}) from {url}")
        root = ET.parse(path)
        # Keep mathematical superscripts legible after stripping XHTML (e.g. 10^25).
        for span in root.findall(".//{*}span[@class='oj-super']"):
            if span.text and span.text.strip().isdigit():
                span.text = "^" + span.text
        by_id = {node.get("id"): node for node in root.findall(".//{*}div[@class='eli-subdivision']")}
        for number in range(1, count + 1):
            article = by_id[f"art_{number}"]
            title = article.find("./{*}div[@class='eli-title']/{*}p")
            heading = " ".join("".join(title.itertext()).split()).rstrip("`")
            words = []
            for para in article.findall(".//{*}p"):
                if para.get("class") not in {"oj-ti-art", "oj-sti-art"}:
                    words.extend("".join(para.itertext()).split())
            for start in range(0, len(words), 120):
                end = min(start + 144, len(words))
                yield {"id": f"{act}/{number}/{start + 1}-{end}",
                       "text": heading + "\n" + " ".join(words[start:end])}
                if end == len(words):
                    break


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="directory containing ai-act-en.xhtml and gdpr-en.xhtml")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    args.output.write_bytes((json.dumps({"passages": list(passages(args.directory))},
                                        ensure_ascii=False, indent=2) + "\n").encode())
