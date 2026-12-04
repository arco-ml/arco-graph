"""Acquire hash-pinned public manuals and recognize literal references within this bank."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from functools import lru_cache
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
from tempfile import NamedTemporaryFile
from urllib.parse import unquote
from urllib.request import urlopen


MANIFEST = Path(__file__).with_name("manifest.json")


def make_index(documents):
    """Only exact page names from the same upstream publication resolve."""
    return {(d["repository"], PurePosixPath(d["path"]).stem): d["key"] for d in documents}


@lru_cache(maxsize=1)
def page_index():
    return make_index(json.loads(MANIFEST.read_text(encoding="utf-8"))["documents"])


def explicit_links(record, line, index=None):
    """Return one target key per distinct literal reference on this physical line."""
    repo = record["repository"]
    if repo == "tldr-pages/tldr":
        if not line.startswith("> "):
            return []
        names = [name.replace(" ", "-") for name in re.findall(r"`([^`]+)`", line)]
    else:
        text = re.sub(r"`[^`]*`", "", line)
        if repo == "obsidianmd/obsidian-help":
            names = re.findall(r"\[\[([^|#\]]+)(?:[#|][^\]]*)?\]\]", text)
        elif repo == "datacarpentry/spreadsheet-ecology-lesson":
            # The frozen lesson points directly to sibling Markdown chapters.
            names = [unquote(name) for name in re.findall(r"(?<!!)\[[^\]]+\]\(([^/:?#()]+)\.md\)", text)]
        else:
            return []
    if index is None:
        found = (page_index().get((repo, name)) for name in names)
    else:
        found = (index.get((repo, name)) for name in names)
    return list(dict.fromkeys(key for key in found if key and key != record["key"]))


def matches(data, record):
    return len(data) == record["bytes"] and hashlib.sha256(data).hexdigest() == record["sha256"]


def acquire(record, directory, offline):
    path = directory / record["file"]
    if path.exists():
        if not matches(path.read_bytes(), record):
            raise ValueError(f"{path}: existing file differs from the frozen source")
        return
    if offline:
        raise FileNotFoundError(path)
    with urlopen(record["url"], timeout=45) as response:
        data = response.read(record["bytes"] + 1)
    if not matches(data, record):
        raise ValueError(f"{record['url']}: size or SHA-256 differs from manifest")
    with NamedTemporaryFile(dir=directory, delete=False) as staged:
        try:
            staged.write(data)
            staged.close()
            Path(staged.name).replace(path)
        finally:
            Path(staged.name).unlink(missing_ok=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--offline", action="store_true", help="verify files already present")
    args = parser.parse_args()
    records = json.loads(MANIFEST.read_text(encoding="utf-8"))["documents"]
    args.directory.mkdir(parents=True, exist_ok=True)
    with ThreadPoolExecutor(max_workers=5) as pool:
        for _ in pool.map(lambda record: acquire(record, args.directory, args.offline), records):
            pass
    print(f"{len(records)} verified files, {sum(r['bytes'] for r in records)} bytes")


if __name__ == "__main__":
    main()
