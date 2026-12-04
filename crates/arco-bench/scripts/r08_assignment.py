"""One-to-one assignment for matching grounded relation proposals to reference claims."""
from collections import deque
from math import inf


def assign_matches(candidates, exact_candidates, *, proposal_keys=None):
    """Maximize matched proposals, then exact matches. Return proposal index -> reference index.

    Both arguments contain one iterable of nonnegative reference indices per proposal.
    Canonical, sortable proposal_keys break remaining ties between otherwise equivalent
    candidates, e.g. when reporting which of two differently worded proposals was extra.
    """
    eligible = [tuple(sorted(set(refs))) for refs in candidates]
    exact = [set(refs) for refs in exact_candidates]
    if len(eligible) != len(exact):
        raise ValueError("one exact-candidate set is required per proposal")
    if any(not exact[i].issubset(refs) for i, refs in enumerate(eligible)):
        raise ValueError("exact matches must also be eligible matches")
    if proposal_keys is None:
        proposal_keys = [None] * len(eligible)
    if len(proposal_keys) != len(eligible):
        raise ValueError("one tie-break key is required per proposal")

    order = sorted(range(len(eligible)), key=lambda i: (eligible[i], sorted(exact[i]), proposal_keys[i]))
    assigned, owner = {}, {}
    while True:
        # A forward assignment costs zero if exact and one otherwise. Traversing an
        # existing assignment backwards refunds that cost. A cheapest augmenting
        # path thus minimizes the number of inexact matches at the next cardinality.
        queue = deque(i for i in order if i not in assigned)
        left_cost = dict.fromkeys(queue, 0)
        right_cost, parent = {}, {}
        while queue:
            i = queue.popleft()
            for ref in eligible[i]:
                if assigned.get(i) == ref:
                    continue
                cost = left_cost[i] + int(ref not in exact[i])
                if cost >= right_cost.get(ref, inf):
                    continue
                right_cost[ref], parent[ref] = cost, i
                previous = owner.get(ref)
                if previous is not None:
                    refund = int(ref not in exact[previous])
                    if cost - refund < left_cost.get(previous, inf):
                        left_cost[previous] = cost - refund
                        queue.append(previous)

        free = (ref for ref in right_cost if ref not in owner)
        ref = min(free, key=lambda g: (right_cost[g], g), default=None)
        if ref is None:
            return assigned
        while ref is not None:
            i = parent[ref]
            former_ref = assigned.get(i)
            assigned[i], owner[ref] = ref, i
            ref = former_ref
