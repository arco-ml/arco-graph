import unittest

from r08_relations import equivalent
from r08_v2_equivalence import conditions_equivalent, endpoint_equivalent


class EquivalenceSafeguards(unittest.TestCase):
    def assert_condition(self, result, predicted, reference):
        self.assertEqual(conditions_equivalent(predicted, reference, "compressor library", equivalent), result)

    def test_only_the_same_minimum_and_all_scopes_match(self):
        ref = "sui server ∧ >= 1.4.0"
        self.assert_condition(True, ref, ref)
        self.assert_condition(True, "sui server ∧ ≥ 1.4.0", ref)
        for changed in ("sui server", ">= 1.4.0", "sui server ∧ = 1.4.0", "sui server ∧ > 1.4.0",
                        "sui server ∧ 1.4.0", "sui server ∧ >= 1.4.1", ">= 1.4.0 ∧ sui server"):
            with self.subTest(changed=changed):
                self.assert_condition(False, changed, ref)

    def test_qualifier_framing_preserves_negation_units_and_time(self):
        self.assert_condition(True, "la spedizione è in ritardo", "qualora la spedizione è in ritardo")
        self.assert_condition(True, None, None)
        for a, b in ((None, "on request"), ("on request", None), ("when requested", "only when requested"),
                     ("six", "six weeks"), ("after the decision", "the decision"),
                     ("the driver is authorised", "the driver is not authorised"),
                     ("the delay", "the delay is temporary")):
            with self.subTest(a=a, b=b):
                self.assert_condition(False, a, b)

    def test_composed_qualifiers_share_a_single_framing_budget(self):
        self.assert_condition(False, "il possesso di badge ∧ il possesso di licenza",
                              "badge ∧ licenza")
        self.assert_condition(True, "il badge ∧ la licenza", "badge ∧ licenza")

    def test_endpoint_framing_and_attested_names(self):
        text = "Prima della partenza serve la licenza comunitaria."
        for a, b in (("licenza comunitaria", "il possesso di una licenza comunitaria"),
                     ("LA licenza comunitaria", "licenza comunitaria"),
                     ("licenza", "licenza comunitaria")):
            self.assertTrue(endpoint_equivalent(a, b, "partenza", text, equivalent))

    def test_substantive_additions_require_support_and_distinct_ids_stay_distinct(self):
        for a, b, text in (("fake libfoo", "libfoo", "The compiler requires libfoo."),
                           ("not libfoo", "libfoo", "The compiler does not require libfoo."),
                           ("PDO PGSQL", "PGSQL", "Le estensioni PGSQL e PDO PGSQL richiedono libpq."),
                           ("package 2", "package", "Use package 2 for the beta."),
                           ("this component and caching", "this component", "this component and caching"),
                           ("driver_2 packet", "packet", "driver_2 packet")):
            with self.subTest(a=a, b=b):
                self.assertFalse(endpoint_equivalent(a, b, "system", text, equivalent))


if __name__ == "__main__":
    unittest.main()
