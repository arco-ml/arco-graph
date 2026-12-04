import json
import math
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from r08_evaluate import compare, hit, ndcg, ratio_interval, recall, score_run, validate


class RankingMetrics(unittest.TestCase):
    def test_ndcg_is_one_when_the_only_relevant_passage_is_first(self):
        self.assertEqual(ndcg(["a", "b", "c"], {"a": 1}, 10), 1.0)

    def test_ndcg_discounts_a_relevant_passage_at_rank_two(self):
        self.assertAlmostEqual(ndcg(["x", "a"], {"a": 1}, 10), 1 / math.log2(3))

    def test_ndcg_uses_the_grade_as_gain(self):
        expected = (1 + 2 / math.log2(3)) / (2 + 1 / math.log2(3))
        self.assertAlmostEqual(ndcg(["b", "a"], {"a": 2, "b": 1}, 10), expected)

    def test_ndcg_ignores_passages_beyond_the_cutoff(self):
        ranked = [f"x{i}" for i in range(10)] + ["a"]
        self.assertEqual(ndcg(ranked, {"a": 1}, 10), 0.0)

    def test_recall_counts_relevant_passages_within_the_cutoff(self):
        self.assertEqual(recall(["a", "x", "b"], {"a": 1, "b": 1}, 2), 0.5)

    def test_hit_is_one_when_any_relevant_passage_is_within_the_cutoff(self):
        self.assertEqual(hit(["x", "a"], {"a": 1}, 2), 1.0)
        self.assertEqual(hit(["x", "a"], {"a": 1}, 1), 0.0)


class RunScoring(unittest.TestCase):
    def setUp(self):
        self.questions = [
            {"id": "q1", "class": "codes", "text": "E42", "relevant": {"a": 1}},
            {"id": "q2", "class": "paraphrase", "text": "non parte", "relevant": {"b": 1}},
        ]

    def test_scores_each_question_by_id(self):
        scores = score_run(self.questions, {"q1": ["a"], "q2": ["x", "b"]}, 10)
        self.assertEqual(scores["q1"]["ndcg"], 1.0)
        self.assertAlmostEqual(scores["q2"]["ndcg"], 1 / math.log2(3))

    def test_a_question_missing_from_the_run_scores_zero(self):
        scores = score_run(self.questions, {"q1": ["a"]}, 10)
        self.assertEqual(scores["q2"], {"ndcg": 0.0, "recall": 0.0, "hit": 0.0})

    def test_a_run_for_unknown_questions_is_rejected(self):
        with self.assertRaisesRegex(ValueError, "unknown question"):
            score_run(self.questions, {"q9": ["a"]}, 10)

    def test_a_ranking_with_a_repeated_passage_is_rejected(self):
        with self.assertRaisesRegex(ValueError, "repeated passage"):
            score_run(self.questions, {"q1": ["a", "a"]}, 10)

    def test_recall_has_its_own_cutoff(self):
        ranked = [f"x{i}" for i in range(10)] + ["a"]
        scores = score_run(self.questions, {"q1": ranked}, 10, recall_k=50)
        self.assertEqual((scores["q1"]["ndcg"], scores["q1"]["recall"]), (0.0, 1.0))


class PairedRatio(unittest.TestCase):
    def test_identical_scores_give_ratio_one_with_no_spread(self):
        scores = [0.2, 0.8, 1.0]
        self.assertEqual(ratio_interval(scores, scores, resamples=200, seed=7), (1.0, 1.0, 1.0))

    def test_a_uniformly_halved_candidate_gives_one_half(self):
        for value in ratio_interval([0.1, 0.4, 0.5], [0.2, 0.8, 1.0], resamples=200, seed=7):
            self.assertAlmostEqual(value, 0.5)

    def test_the_same_seed_gives_the_same_interval(self):
        candidate, reference = [0.3, 0.9, 0.0, 1.0, 0.5], [0.5, 0.7, 0.2, 1.0, 0.4]
        self.assertEqual(ratio_interval(candidate, reference, resamples=500, seed=3),
                         ratio_interval(candidate, reference, resamples=500, seed=3))

    def test_equal_means_on_opposite_questions_give_a_wide_interval(self):
        reference = [1.0] * 10 + [0.0] * 10
        candidate = [0.0] * 10 + [1.0] * 10
        ratio, low, high = ratio_interval(candidate, reference, resamples=2000, seed=1)
        self.assertEqual(ratio, 1.0)
        self.assertLess(low, 0.95)
        self.assertGreater(high, 1.05)

    def test_a_resample_where_only_the_candidate_scores_counts_as_unbounded(self):
        _, _, high = ratio_interval([1.0, 1.0, 1.0], [1.0, 0.0, 0.0], resamples=400, seed=5)
        self.assertEqual(high, math.inf)

    def test_rejects_scores_that_are_not_paired(self):
        with self.assertRaisesRegex(ValueError, "paired"):
            ratio_interval([1.0], [1.0, 0.5], resamples=10, seed=0)

    def test_rejects_a_reference_that_scored_zero_everywhere(self):
        with self.assertRaisesRegex(ValueError, "reference scored zero"):
            ratio_interval([1.0, 0.0], [0.0, 0.0], resamples=10, seed=0)


class ClassDecision(unittest.TestCase):
    @staticmethod
    def question(key, group, passage):
        return {"id": key, "class": group, "text": key, "relevant": {passage: 1}}

    def setUp(self):
        self.questions = [self.question("c1", "codes", "a"), self.question("c2", "codes", "b"),
                          self.question("p1", "paraphrase", "c"), self.question("p2", "paraphrase", "d")]
        self.reference = {"c1": ["a"], "c2": ["b"], "p1": ["c"], "p2": ["d"]}
        self.candidate = {"c1": ["a"], "c2": ["b"], "p1": ["x", "c"], "p2": ["x"]}

    def compare(self, candidate=None, reference=None, min_quality=0.5):
        return compare(self.questions, candidate or self.candidate, reference or self.reference,
                       k=10, recall_k=50, threshold=0.95, min_quality=min_quality, resamples=200, seed=0)

    def test_the_candidate_is_chosen_where_its_lower_bound_reaches_the_threshold(self):
        codes = self.compare()["classes"]["codes"]
        self.assertEqual((codes["questions"], codes["ratio"], codes["decision"]), (2, 1.0, "candidate"))

    def test_the_reference_is_kept_where_the_candidate_falls_short(self):
        paraphrase = self.compare()["classes"]["paraphrase"]
        self.assertLess(paraphrase["interval"][0], 0.95)
        self.assertEqual(paraphrase["decision"], "reference")

    def test_the_reference_is_kept_below_the_quality_floor(self):
        second = {"c1": ["x", "a"], "c2": ["x", "b"], "p1": ["c"], "p2": ["d"]}
        codes = self.compare(candidate=second, reference=second, min_quality=0.7)["classes"]["codes"]
        self.assertEqual((codes["ratio"], codes["decision"]), (1.0, "reference"))

    def test_a_candidate_that_scores_where_the_reference_never_does_is_chosen(self):
        silent = {"c1": ["x"], "c2": ["x"], "p1": ["c"], "p2": ["d"]}
        codes = self.compare(reference=silent)["classes"]["codes"]
        self.assertEqual((codes["ratio"], codes["interval"], codes["decision"]), (None, None, "candidate"))

    def test_all_questions_are_also_reported_together_without_a_decision(self):
        overall = self.compare()["all"]
        self.assertEqual(overall["questions"], 4)
        self.assertNotIn("decision", overall)

    def test_the_report_is_strict_json_when_an_interval_is_unbounded(self):
        questions = [self.question(f"q{i}", "codes", "a") for i in range(3)]
        candidate = {f"q{i}": ["a"] for i in range(3)}
        reference = {"q0": ["a"], "q1": ["x"], "q2": ["x"]}
        report = compare(questions, candidate, reference, k=10, recall_k=50, threshold=0.95,
                         min_quality=0.5, resamples=400, seed=5)
        self.assertIsNone(report["classes"]["codes"]["interval"][1])
        json.dumps(report, allow_nan=False)


class CommandLine(unittest.TestCase):
    def run_cli(self, *extra):
        questions = [{"id": "q1", "class": "codes", "text": "E42", "relevant": {"a": 1}}]
        with tempfile.TemporaryDirectory() as directory:
            paths = {}
            for name, content in [("questions", {"questions": questions}),
                                  ("candidate", {"system": "C5", "results": {"q1": ["a"]}}),
                                  ("reference", {"system": "C1", "results": {"q1": ["a"]}})]:
                paths[name] = Path(directory) / f"{name}.json"
                paths[name].write_text(json.dumps(content), encoding="utf-8")
            return subprocess.run(
                [sys.executable, "-B", str(Path(__file__).with_name("r08_evaluate.py")), str(paths["questions"]),
                 "--candidate", str(paths["candidate"]), "--reference", str(paths["reference"]), *extra],
                capture_output=True, text=True, encoding="utf-8")

    def test_prints_the_decision_per_class_with_the_system_names(self):
        done = self.run_cli("--min-quality", "0.5", "--resamples", "50")
        self.assertEqual(done.returncode, 0, done.stderr)
        report = json.loads(done.stdout)
        self.assertEqual((report["candidate"], report["reference"]), ("C5", "C1"))
        self.assertEqual(report["classes"]["codes"]["decision"], "candidate")

    def test_the_quality_floor_must_be_declared(self):
        done = self.run_cli()
        self.assertNotEqual(done.returncode, 0)
        self.assertIn("--min-quality", done.stderr)


class QuestionValidation(unittest.TestCase):
    def test_accepts_graded_judgments(self):
        validate([{"id": "q1", "class": "codes", "text": "E42", "relevant": {"a": 2, "b": 1}}])

    def test_rejects_duplicate_ids(self):
        row = {"id": "q1", "class": "codes", "text": "E42", "relevant": {"a": 1}}
        with self.assertRaisesRegex(ValueError, "duplicate question"):
            validate([row, dict(row)])

    def test_rejects_a_question_without_relevant_passages(self):
        with self.assertRaisesRegex(ValueError, "no relevant passage"):
            validate([{"id": "q1", "class": "codes", "text": "E42", "relevant": {}}])

    def test_rejects_a_grade_that_is_not_a_positive_integer(self):
        for grade in (0, -1, 1.5, True, "1"):
            with self.subTest(grade=grade), self.assertRaisesRegex(ValueError, "grade"):
                validate([{"id": "q1", "class": "codes", "text": "E42", "relevant": {"a": grade}}])

    def test_rejects_a_missing_class(self):
        with self.assertRaisesRegex(ValueError, "class"):
            validate([{"id": "q1", "class": " ", "text": "E42", "relevant": {"a": 1}}])


if __name__ == "__main__":
    unittest.main()
