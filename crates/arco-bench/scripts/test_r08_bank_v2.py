import copy
import unittest

from r08_bank_v2 import validate_qualifier
from r08_relations import BANK, blind, load_bank


class BankV2Tests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        _, old = load_bank(BANK)
        _, new = load_bank(BANK.with_name("r08-rel-01-v2"))
        cls.old = {r["id"]: r for r in old}
        cls.new = {r["id"]: r for r in new}

    def test_blind_inputs_and_primary_citations(self):
        self.assertEqual(list(map(blind, self.new.values())), list(map(blind, self.old.values())))
        for r in self.new.values():
            if r["group"] != "stress":
                for c in r["claims"]:
                    self.assertEqual(c["evidence"], r["text"], r["id"])

    def test_implicit_referent_and_version_minima(self):
        self.assertEqual(self.new["sw-002"]["claims"], [])
        self.assertTrue(self.new["sw-002"]["reason"])
        for key, name, minimum in (("sw-041", "libzstd", "1.4.0"), ("sw-050", "libcurl", "7.29.0")):
            c, = self.new[key]["claims"]
            self.assertEqual((c["object"], c["condition"]), (name, ">= " + minimum))
            self.assertIn(c["minimum_version"]["evidence"], c["evidence"])
            for wrong in ("> " + minimum, minimum, None):
                with self.assertRaises(ValueError):
                    validate_qualifier(key, {**c, "condition": wrong})
        for key, expected in (("sw-044", ["5.3", "5.4"]), ("sw-144", ["1.0.5", "2.1.9"])):
            self.assertEqual([c["minimum_version"]["value"] for c in self.new[key]["claims"]], expected)
        for c in self.new["sw-069"]["claims"]:
            self.assertNotIn("minimum_version", c)
        for r in self.new.values():
            for c in r["claims"]:
                if c["predicate"] == "FIXED_IN":
                    self.assertNotIn("minimum_version", c)

    def test_qualifier_parts_must_be_grounded_and_ordered(self):
        c, = self.new["sw-122"]["claims"]
        parts = c["condition"].split(" ∧ ")
        self.assertEqual(parts, ["Nelle SAPI CLI e phpdbg", "quando si esegue come root"])
        for wrong in (list(reversed(parts)), ["non attestato"], [parts[0], "", parts[1]]):
            with self.assertRaises(ValueError):
                validate_qualifier("sw-122", {**c, "condition": " ∧ ".join(wrong)})
        c = copy.deepcopy(self.new["sw-050"]["claims"][0])
        c["minimum_version"]["evidence"] = c["minimum_version"]["value"]
        with self.assertRaisesRegex(ValueError, "inclusive minimum"):
            validate_qualifier("sw-050", c)

    def test_shared_and_driver_qualifiers(self):
        claims = self.new["lg-139"]["claims"]
        self.assertEqual(len(claims), 2)
        self.assertEqual({c["subject"] for c in claims}, {"effettuare trasporti di cabotaggio"})
        license_claim, certificate_claim = sorted(claims, key=lambda c: "attestato" in c["object"])
        common = set(license_claim["condition"].split(" ∧ "))
        conditional = set(certificate_claim["condition"].split(" ∧ "))
        self.assertIn("alle condizioni fissate dal presente capo", common)
        self.assertTrue(any("conto terzi" in s for s in common))
        self.assertTrue(common < conditional)
        self.assertEqual(len(conditional - common), 1)
        self.assertIn("cittadino di un paese terzo", (conditional - common).pop())
        self.assertIn("licenza", license_claim["object"])
        self.assertIn("attestato", certificate_claim["object"])

    def test_procedural_boundary(self):
        for key in ("lg-007", "lg-020"):
            claim, = self.new[key]["claims"]
            self.assertEqual(claim["predicate"], "TRIGGERS", key)
        claim, = self.new["lg-071"]["claims"]
        self.assertEqual(claim["predicate"], "REQUIRES")
        self.assertEqual(self.new["lg-075"]["claims"], [])


if __name__ == "__main__":
    unittest.main()
