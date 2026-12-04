import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import numpy as np

from r08_vectors import expand, rank, seed_queries


class ExactSearch(unittest.TestCase):
    def test_orders_passages_by_cosine_similarity(self):
        passages = np.array([[1.0, 0.0], [0.0, 1.0], [0.9, 0.1]])
        self.assertEqual(rank(np.array([[1.0, 0.0]]), passages, ["a", "b", "c"], 3), [["a", "c", "b"]])

    def test_vector_length_does_not_change_the_order(self):
        passages = np.array([[0.5, 0.0], [10.0, 10.0]])
        self.assertEqual(rank(np.array([[1.0, 0.0]]), passages, ["a", "b"], 2), [["a", "b"]])

    def test_equal_scores_are_ordered_by_passage_id(self):
        passages = np.array([[1.0, 0.0], [1.0, 0.0], [1.0, 0.0]])
        self.assertEqual(rank(np.array([[1.0, 0.0]]), passages, ["p2", "p3", "p1"], 3), [["p1", "p2", "p3"]])

    def test_returns_at_most_k_passages_per_query(self):
        passages = np.array([[1.0, 0.0], [0.0, 1.0]])
        queries = np.array([[1.0, 0.0], [0.0, 1.0]])
        self.assertEqual(rank(queries, passages, ["a", "b"], 1), [["a"], ["b"]])


class SeedExpansion(unittest.TestCase):
    def setUp(self):
        self.ids = ["a", "b", "c"]
        self.passages = np.array([[2.0, 0.0], [0.0, 1.0], [1.0, 1.0]])

    def test_the_query_is_the_mean_direction_of_the_first_seeds(self):
        vectors, answered = seed_queries([["a", "b", "c"]], self.ids, self.passages, seed_count=2)
        np.testing.assert_allclose(vectors[0], [2 ** -0.5, 2 ** -0.5])
        self.assertEqual(list(answered), [True])

    def test_a_question_without_seeds_is_not_answered(self):
        _, answered = seed_queries([[], ["a"]], self.ids, self.passages, seed_count=2)
        self.assertEqual(list(answered), [False, True])

    def test_an_unknown_seed_is_rejected(self):
        with self.assertRaisesRegex(ValueError, "unknown passage"):
            seed_queries([["z"]], self.ids, self.passages, seed_count=2)

    def test_expansion_ranks_every_passage_and_leaves_unseeded_questions_empty(self):
        results = expand({"q1": ["a", "b"], "q2": []}, ["q1", "q2"], self.ids, self.passages, seed_count=2, k=3)
        self.assertEqual(results, {"q1": ["c", "a", "b"], "q2": []})

    def test_a_question_missing_from_the_seed_run_is_left_empty(self):
        results = expand({}, ["q1"], self.ids, self.passages, seed_count=2, k=3)
        self.assertEqual(results, {"q1": []})


class CommandLine(unittest.TestCase):
    def run_cli(self, command, *extra, seeds=None):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            np.save(root / "passages.npy", np.array([[1.0, 0.0], [0.0, 1.0]]))
            np.save(root / "questions.npy", np.array([[0.9, 0.1]]))
            (root / "index.json").write_text(json.dumps(
                {"model": "toy", "passages": ["a", "b"], "questions": ["q1"]}), encoding="utf-8")
            if seeds is not None:
                (root / "seeds.json").write_text(json.dumps({"system": "C0", "results": seeds}), encoding="utf-8")
                extra = ("--seeds", str(root / "seeds.json"), *extra)
            done = subprocess.run(
                [sys.executable, "-B", str(Path(__file__).with_name("r08_vectors.py")), command, str(root), *extra],
                capture_output=True, text=True, encoding="utf-8")
        self.assertEqual(done.returncode, 0, done.stderr)
        return json.loads(done.stdout)

    def test_search_ranks_passages_with_the_question_vectors(self):
        self.assertEqual(self.run_cli("search", "--k", "2"),
                         {"system": "C1:toy", "results": {"q1": ["a", "b"]}})

    def test_expand_ranks_passages_from_the_seed_vectors_alone(self):
        self.assertEqual(self.run_cli("expand", "--seed-count", "1", "--k", "2", seeds={"q1": ["b"]}),
                         {"system": "C5:toy:seeds=1", "results": {"q1": ["b", "a"]}})


if __name__ == "__main__":
    unittest.main()
