import unittest

from r03_evaluate import score


class CitationScoring(unittest.TestCase):
    def setUp(self):
        self.claim = {"subject": {"kind": "Place", "name": "Straße"}, "predicate": "contains",
                      "object": {"kind": "Place", "name": "Hof"}}
        self.gold = [{"id": "sample", "domain": "test", "text": "heading\nfirst\nsecond\n",
                      "expected": [{**self.claim, "line": 2}]}]
        self.receipts = {"sample": {"document": "uid", "revision": 7, "claims": 1}}
        self.source = {"document": "uid", "revision": 7, "key": "sample", "branch": 0}

    def evaluate(self, claim, location, **pointer):
        row = {**claim, "sources": [{**self.source, "location": location, **pointer}]}
        return score(self.gold, [row], self.receipts)["documents"][0]

    def test_labels_and_resolved_ranges(self):
        emitted = {"subject": {"kind": " PLACE", "name": "STRASSE "}, "predicate": "Contains ",
                   "object": {"kind": "place ", "name": " hof "}}
        for first, last in [(2, 2), (1, 2), (2, 3), (1, 3)]:
            with self.subTest(first=first, last=last):
                result = self.evaluate(emitted, {"Lines": {"first": first, "last": last}})
                self.assertEqual((result["strict"]["tp"], result["triple_only"]["tp"]), (1, 1))
                self.assertEqual(result["positive_citations"][0]["subject"], self.claim["subject"])
                self.assertEqual(result["predictions"][0]["subject"], emitted["subject"])

    def test_wrong_range_or_pointer_does_not_localize(self):
        exact = {"Lines": {"first": 2, "last": 2}}
        invalid = [({"Lines": {"first": a, "last": b}}, {}) for a, b in
                   [(0, 2), (1, 4), (3, 3), (2, 1), (True, 2)]]
        invalid += [({"Page": 2}, {})]
        invalid += [(exact, {key: value}) for key, value in
                    [("branch", 1), ("revision", 6), ("document", "other"), ("key", "other")]]
        for location, pointer in invalid:
            with self.subTest(location=location, pointer=pointer):
                result = self.evaluate(self.claim, location, **pointer)
                self.assertEqual((result["strict"]["tp"], result["strict"]["fp"], result["strict"]["fn"]),
                                 (0, 1, 1))
                self.assertEqual(result["triple_only"]["tp"], 1)
                self.assertEqual(len(result["citation_errors_on_expected_triples"]), 1)

    def test_direction_is_significant(self):
        inverse = {**self.claim, "object": self.claim["subject"], "subject": self.claim["object"]}
        result = self.evaluate(inverse, {"Lines": {"first": 2, "last": 2}})
        self.assertEqual((result["triple_only"]["tp"], result["triple_only"]["fp"],
                          result["triple_only"]["fn"]), (0, 1, 1))

    def test_negative_only_document(self):
        self.gold[0].update(expected=[], negative_controls=[{**self.claim, "line": 2, "reason": "denial"}])
        before = score(self.gold, [], self.receipts)["overall"]
        self.assertIsNone(before["strict"]["precision"])
        self.assertIsNone(before["strict"]["recall"])
        self.assertEqual(before["negative_violations"], 0)
        emitted = self.evaluate(self.claim, {"Lines": {"first": 1, "last": 2}})
        self.assertEqual((emitted["strict"]["fp"], len(emitted["negative_violations"])), (1, 1))


if __name__ == "__main__":
    unittest.main()
