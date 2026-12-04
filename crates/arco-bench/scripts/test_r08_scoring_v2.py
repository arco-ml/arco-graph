import unittest

from r08_relations import BANK, evaluate, load_bank, review_passages, score_passage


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
        for invalid in (outputs[:-1], [*outputs[:-1], outputs[0]], [*outputs[:-1], {"id": "st-001"}]):
            with self.assertRaises(ValueError):
                review_passages(rows, invalid)
        with self.assertRaisesRegex(ValueError, "stale result"):
            evaluate(selected, self.protocol, [*outputs[:-1], {**outputs[-1], "sha256": "stale"}])


if __name__ == "__main__":
    unittest.main()
