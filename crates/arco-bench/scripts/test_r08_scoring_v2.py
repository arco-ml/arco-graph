import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from r08_relations import BANK, evaluate, load_bank, review_gate, review_passages, score_passage


class IntegratedScorerTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.protocol, docs = load_bank(BANK.with_name("r08-rel-01-v2"))
        cls.docs = {d["id"]: d for d in docs}

    def proposal(self, doc, n=0, **changes):
        return {**doc["claims"][n], "evidence_bytes": [0, len(doc["text"].encode())], **changes}

    def test_duplicates_and_distinct_technical_entities(self):
        doc = self.docs["sw-092"]
        exact = self.proposal(doc)
        wrapped = {**exact, "subject": "le PGSQL"}
        other = self.proposal(doc, 1)
        for proposals in ([wrapped, exact], [exact, wrapped], [exact, exact]):
            correct, exact_tp, extras, _, pairs = score_passage(doc, self.protocol, proposals)
            self.assertEqual((correct, exact_tp, len(extras), pairs), ({0}, 1, 1, 1))
        correct, exact_tp, extras, _, pairs = score_passage(doc, self.protocol, [other, wrapped])
        self.assertEqual((correct, exact_tp, extras, pairs), ({0, 1}, 1, [], 2))

    def test_equivalent_article_and_invented_or_weakened_assertions(self):
        doc = self.docs["sw-050"]
        for changes in ({"subject": "la " + doc["claims"][0]["subject"]}, {"condition": "version >= 7.29.0"}):
            self.assertEqual(score_passage(doc, self.protocol, [self.proposal(doc, **changes)])[0], {0})
        for changes in ({"object": "not libcurl"}, {"object": "fake libcurl"}, {"condition": "7.29.0"},
                        {"condition": "= 7.29.0"}, {"condition": ">= 7.29"}, {"condition": "> 7.29.0"}):
            with self.subTest(changes=changes):
                self.assertEqual(score_passage(doc, self.protocol, [self.proposal(doc, **changes)])[0], set())
        doc = self.docs["lg-139"]
        wrong_scope = self.proposal(doc, 1, condition=doc["claims"][0]["condition"])
        correct, _, extras, _, pairs = score_passage(doc, self.protocol, [wrong_scope])
        self.assertEqual((correct, len(extras), pairs), (set(), 1, 1))

    def test_citation_containing_gold_must_start_and_end_at_utf8_boundaries(self):
        original = self.docs["sw-041"]
        doc = {**original, "text": "È. " + original["text"] + " ù."}
        start = len("È. ".encode())
        end = start + len(original["text"].encode())
        for interval, expected in (([0, end + 3], {0}), ([1, end + 3], set()), ([0, end + 2], set())):
            with self.subTest(interval=interval):
                proposal = self.proposal(doc, evidence_bytes=interval)
                self.assertEqual(score_passage(doc, self.protocol, [proposal])[0], expected)

    def test_review_subset_keeps_abstentions_and_checks_hashes(self):
        rows = list(self.docs.values())
        outputs = [{"id": d["id"], "sha256": d["sha256"], "proposals": [], "reason": "unresolved"}
                   for d in rows[:60]]
        selected = review_passages(rows, outputs)
        self.assertIsNone(evaluate(selected, self.protocol, outputs)["public"]["precision"])
        for invalid in (outputs[:-1], [*outputs[:-1], outputs[0]], [*outputs[:-1], {"id": "unknown"}]):
            with self.assertRaises(ValueError):
                review_passages(rows, invalid)
        with self.assertRaisesRegex(ValueError, "stale result"):
            evaluate(selected, self.protocol, [*outputs[:-1], {**outputs[-1], "sha256": "stale"}])

    def test_review60_mixed_sample_reports_micro_counts_for_each_population(self):
        outputs = []
        expected_gold = {}
        for group in ("software", "logistics", "stress"):
            rows = [d for d in self.docs.values() if d["group"] == group][:20]
            expected_gold[group] = sum(len(d["claims"]) for d in rows)
            first = next(d["id"] for d in rows if d["claims"])
            for d in rows:
                proposals = [self.proposal(d)] if d["id"] == first else []
                if proposals and group == "software":
                    proposals.append(proposals[0])  # One extra public proposal.
                outputs.append({"id": d["id"], "sha256": d["sha256"],
                                "proposals": proposals, "reason": "test abstention"})

        with tempfile.TemporaryDirectory() as directory:
            predictions = Path(directory) / "predictions.json"
            report = Path(directory) / "report.json"
            predictions.write_text(json.dumps({"pipeline": "mixed-sample-test", "passages": outputs}),
                                   encoding="utf-8")
            runner = Path(__file__).with_name("r08_relations.py")
            subprocess.run([sys.executable, "-B", runner, "--bank", BANK.with_name("r08-rel-01-v2"),
                            "review60", predictions, report], check=True)
            result = json.loads(report.read_text(encoding="utf-8"))
        quality = result["quality"]
        public_gold = expected_gold["software"] + expected_gold["logistics"]
        for summary, expected in (
                (quality["public"], (40, 2, 1, public_gold - 2, 2 / 3)),
                (quality["by_group"]["stress"], (20, 1, 0, expected_gold["stress"] - 1, 1.0)),
                (quality["total"], (60, 3, 1, sum(expected_gold.values()) - 3, 3 / 4))):
            self.assertEqual(tuple(summary[k] for k in ("passages", "tp", "fp", "fn", "precision")), expected)
        self.assertEqual(result["review_gate"], {"population": "public", "strict_threshold": 0.90,
                         "applicable": False, "precision_defined": True, "threshold_met": False, "passed": None})

    def test_review60_verifies_membership_and_original_proposals_independently(self):
        groups = [[d for d in self.docs.values() if d["group"] == g]
                  for g in ("software", "logistics", "stress")]

        def submission(d):
            return {"id": d["id"], "sha256": d["sha256"], "reason": "abstain",
                    "proposals": [self.proposal(d, i) for i in range(len(d["claims"]))]}

        outputs = [submission(d) for rows in groups for d in rows[:20]]
        seal = {"ids": [p["id"] for p in reversed(outputs)]}
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            predictions, reference, report = (root / name for name in ("proposals.json", "seal.json", "report.json"))
            command = [sys.executable, "-B", Path(__file__).with_name("r08_relations.py"), "--bank",
                       BANK.with_name("r08-rel-01-v2"), "review60", predictions, report]

            def save(rows):
                predictions.write_text(json.dumps({"pipeline": "test", "passages": rows}), encoding="utf-8")

            def run(with_seal):
                args = [*command, "--sealed-sample", reference] if with_seal else command
                subprocess.run(args, check=True, capture_output=True)
                return json.loads(report.read_text(encoding="utf-8"))

            save(outputs)
            diagnostic = run(False)
            self.assertTrue(diagnostic["review_gate"]["threshold_met"])
            self.assertIsNone(diagnostic["review_gate"]["passed"])
            reference.write_text(json.dumps(seal), encoding="utf-8")
            ids_only = run(True)
            self.assertTrue(ids_only["review_identity"]["ids_verified"])
            self.assertFalse(ids_only["review_identity"]["submission_verified"])
            self.assertIsNone(ids_only["review_gate"]["passed"])
            seal["submission_sha256"] = hashlib.sha256(predictions.read_bytes()).hexdigest()
            reference.write_text(json.dumps(seal), encoding="utf-8")
            self.assertTrue(run(True)["review_gate"]["passed"])

            # The replacement is a genuine passage with valid content SHA and the same group.
            for rows, message in (([submission(groups[0][20]), *outputs[1:]], b"IDs differ"),
                                  ([{**outputs[0], "reason": "revised"}, *outputs[1:]], b"SHA-256 mismatch")):
                save(rows)
                with self.assertRaises(subprocess.CalledProcessError) as error:
                    run(True)
                self.assertIn(message, error.exception.stderr)

    def test_only_public_precision_above_the_strict_bound_can_pass(self):
        sizes = {g: {"passages": 20} for g in ("software", "logistics", "stress")}
        for hits, false, precision, expected in ((9, 1, 0.9, False), (10, 1, 10/11, True),
                                                  (0, 0, None, False)):
            quality = {"by_group": sizes, "public": {"tp": hits, "fp": false, "precision": precision}}
            gate = review_gate(quality, original_verified=True)
            self.assertEqual((gate["passed"], gate["precision_defined"]), (expected, precision is not None))
        sizes["software"] = {"passages": 40}
        sizes["stress"] = {"passages": 0}
        quality = {"by_group": sizes, "public": {"tp": 10, "fp": 0, "precision": 1.0}}
        gate = review_gate(quality, original_verified=True)
        self.assertFalse(gate["applicable"])
        self.assertIsNone(gate["passed"])


if __name__ == "__main__":
    unittest.main()
