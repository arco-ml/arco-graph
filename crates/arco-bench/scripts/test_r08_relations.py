import unittest

from r08_relations import BANK, digest, evaluate, read, spans


class ScoringTests(unittest.TestCase):
    def setUp(self):
        self.protocol = read(BANK / "protocol.json")
        text = "Da v2, Èta richiede B."
        self.claim = {"subject": "Èta", "object": "B", "predicate": "REQUIRES",
                      "modality": "affirmed", "condition": "Da v2", "evidence": text}
        self.doc = {"id": "test", "group": "software", "domain": "software", "lang": "it", "text": text,
                    "family": "test", "sha256": digest(text.encode()), "claims": [self.claim]}

    def score(self, **changes):
        p = {**self.claim, "evidence_bytes": [0, len(self.doc["text"].encode())], **changes}
        out = {"id": "test", "sha256": self.doc["sha256"], "proposals": [p]}
        return evaluate([self.doc], self.protocol, [out])["public"]

    def test_exact_qualified_assertion_and_utf8_interval(self):
        self.assertEqual(list(spans(self.doc["text"], "Èta")), [(7, 11)])
        self.assertEqual(self.score()["tp"], 1)
        for changes in ({"subject": "B", "object": "Èta"}, {"modality": "negated"}, {"condition": None},
                        {"evidence_bytes": [0, len(self.doc["text"])]}, {"source_valid": False}):
            with self.subTest(changes=changes):
                result = self.score(**changes)
                self.assertEqual((result["tp"], result["fp"], result["fn"]), (0, 1, 1))

    def test_symmetric_alternative_and_duplicate(self):
        self.claim.update(predicate="CONFLICTS_WITH", evidence="Èta richiede B",
                          evidence_alternatives=[self.doc["text"]])
        self.assertEqual(self.score(subject="B", object="Èta")["tp"], 1)
        proposal = {**self.claim, "evidence_bytes": list(next(spans(self.doc["text"], self.claim["evidence"])))}
        outputs = [{"id": "test", "sha256": self.doc["sha256"], "proposals": [proposal, proposal]}]
        score = evaluate([self.doc], self.protocol, outputs)["public"]
        self.assertEqual((score["tp"], score["fp"], score["fn"]), (1, 1, 0))

    def test_abstention_and_wrong_source(self):
        outputs = [{"id": "test", "sha256": self.doc["sha256"], "proposals": [], "reason": "unresolved"}]
        result = evaluate([self.doc], self.protocol, outputs)["public"]
        self.assertIsNone(result["precision"])
        self.assertEqual(result["recall"], 0)
        outputs[0]["sha256"] = "stale"
        with self.assertRaises(ValueError):
            evaluate([self.doc], self.protocol, outputs)
        with self.assertRaises(ValueError):
            evaluate([self.doc], self.protocol, [])

    def test_out_of_scope_is_reported(self):
        result = self.score(predicate="OTHER")
        self.assertEqual((result["out_of_scope"], result["fn"]), ({"OTHER": 1}, 1))


if __name__ == "__main__":
    unittest.main()
