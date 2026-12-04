"""Exercise the embedded worker's actual JSON-lines protocol without downloading E5."""
from collections import Counter
from contextlib import redirect_stdout
from io import StringIO
import json
from pathlib import Path
import runpy
import sys
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import numpy as np


WORKER = Path(__file__).resolve().parents[2] / "arco-graphd/src/semantic_worker.py"
PASSAGES = {
    "east": (1.0, 0.0),
    "same direction": (1.0, 0.0),
    "north": (0.0, 1.0),
    "west": (-1.0, 0.0),
    "confidential": (0.6, 0.8),
    "é": (1.0, 0.0),
    "e\u0301": (0.0, 1.0),
}
QUESTIONS = {"first coordinate": (1.0, 0.0), "east": (0.0, 1.0)}


def run_worker(requests):
    observed = []

    class Model:
        def __init__(self, path, **kwargs):
            pass

        def encode(self, texts, *, prompt, **kwargs):
            scalar = isinstance(texts, str)
            items = [texts] if scalar else texts
            observed[-1][prompt].update(items)
            vectors = PASSAGES if prompt == "passage: " else QUESTIONS
            result = np.asarray([vectors[text] for text in items], dtype=np.float32)
            return result[0] if scalar else result

    def frames():
        for request in requests:
            observed.append({"passage: ": Counter(), "query: ": Counter()})
            yield (json.dumps(request) + "\n").encode()

    output = StringIO()
    with patch.dict(sys.modules, {"sentence_transformers": SimpleNamespace(SentenceTransformer=Model)}), \
            patch.object(sys, "stdin", SimpleNamespace(buffer=frames())), \
            patch.object(sys, "argv", [str(WORKER), "fixture-model"]), redirect_stdout(output):
        runpy.run_path(str(WORKER), run_name="__main__")
    return [json.loads(line) for line in output.getvalue().splitlines()], observed


def request(passages, query="first coordinate", limit=None):
    return {"query": query, "passages": passages, "limit": len(passages) if limit is None else limit}


class PassageCacheTests(unittest.TestCase):
    def test_duplicates_reorder_replay_and_edit_reuse_each_exact_text(self):
        initial = ["east", "north", "east", "same direction"]
        reordered = ["same direction", "east", "north", "east"]
        edited = ["same direction", "east", "west", "east"]
        replies, observed = run_worker([
            request(initial), request(reordered), request(reordered, query="east"),
            request(edited), request(edited, limit=2),
        ])
        self.assertEqual([x["passage: "] for x in observed], [
            Counter(["east", "north", "same direction"]), Counter(), Counter(), Counter(["west"]), Counter(),
        ])
        self.assertEqual([x["query: "] for x in observed], [
            Counter(["first coordinate"]), Counter(["first coordinate"]), Counter(["east"]),
            Counter(["first coordinate"]), Counter(["first coordinate"]),
        ])
        self.assertEqual([r["ranked"] for r in replies], [
            [[0, 1], [2, 1], [3, 1], [1, 0]],
            [[0, 1], [1, 1], [3, 1], [2, 0]],
            [[2, 1], [0, 0], [1, 0], [3, 0]],
            [[0, 1], [1, 1], [3, 1], [2, -1]],
            [[0, 1], [1, 1]],
        ])

    def test_withdrawn_text_is_evicted_and_warmup_does_not_change_public_reply(self):
        public = request(["north", "east", "east"])
        private = request(["confidential", "north", "east", "east"])
        replies, observed = run_worker([public, private, public, private])
        cold_public, _ = run_worker([public])
        warmed_by_private, first_private = run_worker([private, public])
        self.assertEqual(replies[0], cold_public[0])
        self.assertEqual(replies[2], cold_public[0])
        self.assertEqual(warmed_by_private[1], cold_public[0])
        self.assertEqual(first_private[1]["passage: "], Counter())
        self.assertEqual(replies[1], replies[3])
        self.assertEqual([i for i, _ in replies[1]["ranked"]], [2, 3, 0, 1])
        self.assertAlmostEqual(replies[1]["ranked"][2][1], 0.6, places=6)
        self.assertEqual([x["passage: "] for x in observed], [
            Counter(["north", "east"]), Counter(["confidential"]), Counter(), Counter(["confidential"]),
        ])

    def test_inference_failure_does_not_return_stale_ranking_or_source_text(self):
        valid = request(["north", "east"])
        invalid = request(["east", "private text missing from the fixture model"])
        replies, _ = run_worker([valid, invalid, valid])
        self.assertEqual(replies, [{"ranked": [[1, 1], [0, 0]]}, {"error": "inference"}])

    def test_exact_input_text_distinguishes_unicode_spellings(self):
        composed, decomposed = "é", "e\u0301"
        replies, observed = run_worker([
            request([composed]), request([decomposed, composed]), request([decomposed, composed]),
        ])
        self.assertEqual([x["passage: "] for x in observed], [
            Counter([composed]), Counter([decomposed]), Counter(),
        ])
        self.assertEqual(replies[1]["ranked"], [[1, 1], [0, 0]])
        self.assertEqual(replies[2], replies[1])

    def test_empty_visible_bank_releases_rows_and_skips_query_inference(self):
        private = request(["confidential", "north"])
        replies, observed = run_worker([private, request([]), private])
        self.assertEqual(replies[1], {"ranked": []})
        self.assertEqual(observed[1], {"passage: ": Counter(), "query: ": Counter()})
        self.assertEqual(replies[0], replies[2])
        self.assertEqual(observed[0]["passage: "], Counter(["confidential", "north"]))
        self.assertEqual(observed[2]["passage: "], observed[0]["passage: "])


if __name__ == "__main__":
    unittest.main()
