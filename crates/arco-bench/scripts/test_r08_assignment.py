import itertools
import unittest

from r08_assignment import assign_matches


class AssignmentTests(unittest.TestCase):
    def test_ambiguous_proposal_leaves_a_reference_for_specific_proposal(self):
        # Both endpoints of the first proposal can refer to either annotated claim;
        # the second proposal can refer to only one (the ambiguity seen in sw-092).
        self.assertEqual(assign_matches([{0, 1}, {0}], [set(), set()]), {0: 1, 1: 0})
        self.assertEqual(assign_matches([{0}, {0, 1}], [set(), set()]), {0: 0, 1: 1})

    def test_cardinality_precedes_exactness(self):
        self.assertEqual(assign_matches([{0, 1}, {0}], [{0}, set()]), {0: 1, 1: 0})

    def test_exactness_and_canonical_keys_break_ties(self):
        self.assertEqual(assign_matches([{0, 1}, {0, 1}], [{1}, {0}]), {0: 1, 1: 0})
        labels = ["z", "a", "m"]
        for perm in itertools.permutations(labels):
            match = assign_matches([{0, 1}] * 3, [set()] * 3, proposal_keys=perm)
            self.assertEqual({perm[i]: ref for i, ref in match.items()}, {"a": 0, "m": 1})
        self.assertEqual(assign_matches([{0}] * 2, [set(), {0}], proposal_keys=["a", "z"]), {1: 0})

    def test_all_small_graphs_against_brute_force(self):
        # Every edge on a 3x2 bipartite graph is absent, equivalent or exact.
        assignments = [refs for refs in itertools.product((None, 0, 1), repeat=3)
                       if len([r for r in refs if r is not None]) == len(set(refs) - {None})]
        for edges in itertools.product(range(3), repeat=6):
            eligible = [{g for g in range(2) if edges[i*2+g]} for i in range(3)]
            exact = [{g for g in range(2) if edges[i*2+g] == 2} for i in range(3)]
            expected = max((sum(g is not None for g in assignment),
                            sum(g in exact[i] for i, g in enumerate(assignment)))
                           for assignment in assignments
                           if all(g is None or g in eligible[i] for i, g in enumerate(assignment)))
            actual = assign_matches(eligible, exact)
            self.assertEqual(len(actual), len(set(actual.values())))
            self.assertTrue(all(g in eligible[i] for i, g in actual.items()))
            self.assertEqual((len(actual), sum(g in exact[i] for i, g in actual.items())),
                             expected, edges)

    def test_empty_graph_and_invalid_inputs(self):
        self.assertEqual(assign_matches([], []), {})
        self.assertEqual(assign_matches([set()], [set()]), {})
        with self.assertRaises(ValueError):
            assign_matches([{1}], [])
        with self.assertRaises(ValueError):
            assign_matches([{1}], [{0}])
        with self.assertRaises(ValueError):
            assign_matches([{1}], [set()], proposal_keys=[])


if __name__ == "__main__":
    unittest.main()
