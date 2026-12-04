import unittest

from r08_relations import BANK, digest, equivalent, evaluate, read, spans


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


class EquivalentSurfaceTests(unittest.TestCase):
    """Same relation, different literal boundaries: cases from the blind review of f1f3c45."""
    def setUp(self):
        self.protocol = read(BANK / "protocol.json")
        self.text = ("Per effettuare i trasporti internazionali è necessario il possesso di una licenza comunitaria e, "
                     "qualora il conducente sia cittadino di un paese terzo, anche di un attestato di conducente.")
        gold = [("effettuare i trasporti internazionali", "il possesso di una licenza comunitaria", None),
                ("effettuare i trasporti internazionali", "un attestato di conducente",
                 "qualora il conducente sia cittadino di un paese terzo")]
        self.doc = {"id": "lg-137", "group": "logistics", "domain": "logistics", "lang": "it", "text": self.text,
                    "family": "road-haulage", "sha256": digest(self.text.encode()),
                    "claims": [{"subject": s, "predicate": "REQUIRES", "object": o, "modality": "affirmed",
                                "condition": c, "evidence": self.text} for s, o, c in gold]}

    def run_score(self, proposals):
        span = [0, len(self.text.encode())]
        out = [{"id": "lg-137", "sha256": self.doc["sha256"],
                "proposals": [{"predicate": "REQUIRES", "modality": "affirmed", "evidence_bytes": span, **p}
                              for p in proposals]}]
        return evaluate([self.doc], self.protocol, out)

    def test_articles_and_light_verbs_around_the_same_endpoint_are_accepted(self):
        result = self.run_score([
            {"subject": "trasporti internazionali", "object": "licenza comunitaria", "condition": None},
            {"subject": "trasporti internazionali", "object": "attestato di conducente",
             "condition": "il conducente sia cittadino di un paese terzo"}])
        self.assertEqual((result["public"]["tp"], result["public"]["fp"]), (2, 0))
        self.assertEqual(result["public"]["exact_tp"], 0)

    def test_equivalence_does_not_forgive_direction_condition_or_modality(self):
        for wrong in ({"subject": "licenza comunitaria", "object": "trasporti internazionali", "condition": None},
                      {"subject": "trasporti internazionali", "object": "licenza comunitaria",
                       "condition": "qualora il conducente sia cittadino di un paese terzo"},
                      {"subject": "trasporti internazionali", "object": "licenza comunitaria", "condition": None,
                       "modality": "negated"}):
            with self.subTest(wrong=wrong):
                self.assertEqual(self.run_score([wrong])["public"]["tp"], 0)

    def test_an_endpoint_that_swallows_the_other_or_adds_many_words_is_rejected(self):
        self.assertFalse(equivalent("trasporti internazionali è necessario il possesso di una licenza comunitaria",
                                    "il possesso di una licenza comunitaria", other="effettuare i trasporti internazionali"))
        self.assertFalse(equivalent("a conformity assessment body shall assess the compliance",
                                    "assess the compliance", other="application"))
        self.assertFalse(equivalent("il", "il possesso", other="x"))

    def test_the_same_relation_counts_once_even_in_two_equivalent_forms(self):
        result = self.run_score([
            {"subject": "trasporti internazionali", "object": "licenza comunitaria", "condition": None},
            {"subject": "effettuare i trasporti internazionali", "object": "una licenza comunitaria", "condition": None}])
        self.assertEqual((result["public"]["tp"], result["public"]["fp"]), (1, 1))

    def test_a_citation_that_contains_the_annotated_sentence_is_accepted(self):
        text = "Maple requires Syrup. Before build 17, Cedar requires Cone."
        doc = {"id": "st-x", "group": "stress", "domain": "software", "lang": "en", "text": text, "pair": "p",
               "family": "p", "sha256": digest(text.encode()),
               "claims": [{"subject": "Maple", "predicate": "REQUIRES", "object": "Syrup", "modality": "affirmed",
                           "condition": None, "evidence": "Maple requires Syrup."}]}
        def score(interval):
            out = [{"id": "st-x", "sha256": doc["sha256"], "proposals": [
                {"subject": "Maple", "predicate": "REQUIRES", "object": "Syrup", "modality": "affirmed",
                 "condition": None, "evidence_bytes": interval}]}]
            return evaluate([doc], self.protocol, out)["by_group"]["stress"]["tp"]
        self.assertEqual(score([0, len(text)]), 1)
        self.assertEqual(score([0, 14]), 0)

    def test_pair_diagnosis_ignores_condition_and_citation(self):
        result = self.run_score([{"subject": "trasporti internazionali", "object": "attestato di conducente",
                                  "condition": None, "evidence_bytes": [0, 5]}])
        self.assertEqual((result["public"]["tp"], result["diagnosis_pairs"]["found"]), (0, 1))


if __name__ == "__main__":
    unittest.main()
