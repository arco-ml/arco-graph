"""Misura il riuso potenziale degli input E5 per l'articolo 4 del GDPR in inglese."""
import argparse
import json
import sys
from collections import Counter
from functools import partial
from pathlib import Path

from transformers import AutoTokenizer

sys.path.insert(0, str(Path(__file__).resolve().parents[4] / "crates/arco-bench/scripts"))
from eurlex_corpus import POINT, definition_points
from eurlex_search import EXPECTED_MODEL_SHA256, MODEL_REVISION, digest, passages_and_documents


ARTICLES_SHA256 = "dafda5c411c9b577b815a43374dcc54e70ee07b9d581dfea35ca879fe0cbcba2"


def fixed_windows(article):
    passages, *_ = passages_and_documents([article])
    return passages


def by_point(article, include_preamble=False):
    lines = article["text"].splitlines()
    start = next(i for i, line in enumerate(lines) if POINT.fullmatch(line))
    preamble = "\n".join(lines[:start])
    title = article["title"] + "\n"
    prefix = title + preamble + "\n" if include_preamble else title
    points = definition_points(lines, expected=26)
    return [title + preamble] + [
        f"{prefix}({number}) {body}" for number, body in points.items()
    ]


def measure(old, new, tokenizer):
    # Un'occorrenza precedente può coprire al massimo una nuova occorrenza.
    remaining = Counter(old)
    tokens = tokenizer(["passage: " + s for s in new], add_special_tokens=True,
                       padding=False, truncation=False)["input_ids"]
    lengths = [len(seq) for seq in tokens]
    reused_lengths = []
    for passage, length in zip(new, lengths, strict=True):
        if remaining[passage]:
            reused_lengths.append(length)
            remaining[passage] -= 1
    return {
        "input_precedenti": len(old), "input_attuali": len(new),
        "input_riusabili": len(reused_lengths),
        "token_attuali": sum(lengths), "token_riusabili": sum(reused_lengths),
        "token_massimi_per_input": max(lengths),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("articles", type=Path, help="articles.json del banco EUR-Lex")
    parser.add_argument("checkpoint", type=Path, help="directory locale di E5-small")
    args = parser.parse_args()
    if digest(args.articles) != ARTICLES_SHA256:
        raise ValueError("Il corpus differisce dall'edizione congelata del banco")
    for filename, expected in EXPECTED_MODEL_SHA256.items():
        if digest(args.checkpoint / filename) != expected:
            raise ValueError(f"Checkpoint inatteso: {filename}")
    tokenizer = AutoTokenizer.from_pretrained(args.checkpoint, local_files_only=True)
    rows = json.loads(args.articles.read_bytes())
    article = next(row for row in rows
                   if (row["act"], row["article"], row["lang"]) == ("gdpr", 4, "en"))
    text = article["text"]
    modified = {
        "inizio_preambolo": dict(article, text="Trial " + text),
        "inizio_primo_punto": dict(article, text=text.replace("(1) ", "(1) Trial ", 1)),
        "fine_articolo": dict(article, text=text + " Trial"),
        "titolo": dict(article, title=article["title"] + " Trial"),
    }
    methods = {
        "finestre": fixed_windows,
        "punti": by_point,
        "punti_con_preambolo": partial(by_point, include_preamble=True),
    }
    results = {}
    for method, segment in methods.items():
        old = segment(article)
        results[method] = {
            change: measure(old, segment(new), tokenizer) for change, new in modified.items()
        }
    print(json.dumps({"articles_sha256": ARTICLES_SHA256, "e5_small": MODEL_REVISION,
                      "risultati": results}, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
