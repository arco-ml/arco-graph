import hashlib
import json
from pathlib import Path
import unittest

from r08_evaluate import METRICS, score_run, validate


ROOT = Path(__file__).resolve().parents[3]
FIXTURE = ROOT / "crates/arco-bench/fixtures/r08-recupero-eurlex"
MEASURES = ROOT / "docs/misure-r08-recupero-eurlex"


def load(path):
    return json.loads(path.read_text(encoding="utf-8"))


class FrozenEurLex(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.protocol = load(FIXTURE / "protocol.json")
        cls.questions = load(FIXTURE / "questions.json")["questions"]
        rows = load(FIXTURE / "passages.json")["passages"]
        cls.passages = {row["id"]: row["text"] for row in rows}

    def test_frozen_hashes_use_lf_on_every_platform(self):
        for name in ("passages", "questions"):
            # Text mode translates CRLF checkouts to the LF bytes used at freeze.
            canonical = (FIXTURE / f"{name}.json").read_text(encoding="utf-8").encode("utf-8")
            self.assertEqual(hashlib.sha256(canonical).hexdigest(), self.protocol[f"{name}_sha256"])

    def test_passage_judgments_match_the_original_article_level_holdout(self):
        self.assertEqual(len(self.passages), self.protocol["passages"])
        self.assertEqual(len({key.rsplit("/", 1)[0] for key in self.passages}), self.protocol["articles"])
        self.assertEqual(len(self.questions), self.protocol["questions"])
        validate(self.questions)
        original_rows = []
        grades = set()
        for row in self.questions:
            with self.subTest(question=row["id"]):
                judgments = row["relevant"]
                self.assertLessEqual(judgments.keys(), self.passages.keys())
                articles = {key.rsplit("/", 1)[0] for key in judgments}
                self.assertEqual(len(articles), 1)
                self.assertIn(2, judgments.values())
                grades.update(judgments.values())
                act, article = articles.pop().split("/")
                original_rows.append({"id": row["id"], "class": row["class"], "query": row["text"],
                                      "act": act, "article": int(article)})
        self.assertEqual(grades, {1, 2})
        # Reconstruct the original compact, one-row-per-line, LF-terminated file.
        lines = [json.dumps(row, ensure_ascii=False, separators=(",", ":")) for row in original_rows]
        original = "[\n  " + ",\n  ".join(lines) + "\n]\n"
        self.assertEqual(hashlib.sha256(original.encode()).hexdigest(), self.protocol["prior_question_file_sha256"])

    def test_article_51_preserves_the_exponent_in_both_overlapping_windows(self):
        relevant = next(q["relevant"] for q in self.questions if q["id"] == "ha10")
        self.assertEqual(set(relevant), {"ai-act/51/1-144", "ai-act/51/121-184"})
        for key in relevant:
            self.assertIn("greater than 10^25", self.passages[key])

    def test_published_runs_reproduce_the_point_estimates(self):
        report = load(MEASURES / "measures.json")["quality"]
        k = self.protocol["ndcg_and_hit_k"]
        recall_k = self.protocol["recall_k"]
        keys = {q["id"] for q in self.questions}
        scores = {}
        for name in ("c0", "small-c1", "small-c5", "base-c1", "base-c5"):
            run = load(MEASURES / f"{name}.json")
            rankings = run["results"]
            self.assertEqual(rankings.keys(), keys)
            for ranking in rankings.values():
                self.assertLessEqual(len(ranking), self.protocol["k_returned"])
                self.assertLessEqual(set(ranking), self.passages.keys())
            self.assertNotIn(run["system"], scores)
            scores[run["system"]] = score_run(self.questions, rankings, k, recall_k)

        classes = {q["class"] for q in self.questions}
        for model, config in self.protocol["models"].items():
            for comparison in ("c0_vs_c1", "c5_vs_c1"):
                result = report[model][comparison]
                self.assertEqual((result["k"], result["recall_k"]), (k, recall_k))
                self.assertEqual(set(result["classes"]), classes)
                expected = ("C0:native-lexical" if comparison == "c0_vs_c1"
                            else f"C5:{config['model']}:seeds={self.protocol['c5_first_native_seeds']}")
                self.assertEqual((result["candidate"], result["reference"]), (expected, f"C1:{config['model']}"))
                for group, section in [("all", result["all"]), *result["classes"].items()]:
                    ids = [q["id"] for q in self.questions if group == "all" or q["class"] == group]
                    self.assertEqual(len(ids), section["questions"])
                    for side in ("candidate", "reference"):
                        scored = scores[result[side]]
                        for metric in METRICS:
                            with self.subTest(model=model, comparison=comparison, group=group, side=side, metric=metric):
                                mean = sum(scored[key][metric] for key in ids) / len(ids)
                                self.assertAlmostEqual(mean, section[side][metric], places=12)


if __name__ == "__main__":
    unittest.main()
