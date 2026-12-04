"""Validate the v2 gold qualifier representation independently of candidate scoring."""
import re

CONJUNCTION = " ∧ "


def validate_qualifier(key, claim):
    condition = claim["condition"]
    version = claim.get("minimum_version")
    evidence = claim["evidence"]
    if condition is not None and not isinstance(condition, str):
        raise ValueError(f"{key}: condition must be a string or null")
    parts = [] if condition is None else condition.split(CONJUNCTION)
    if version is not None:
        if (claim["predicate"] != "REQUIRES" or not isinstance(version, dict)
                or set(version) != {"value", "evidence"}):
            raise ValueError(f"{key}: expected a minimum on a required component")
        value, witness = version["value"], version["evidence"]
        if not isinstance(value, str) or not re.fullmatch(r"[0-9][A-Za-z0-9._-]*", value):
            raise ValueError(f"{key}: invalid minimum version")
        if not parts or parts.pop() != ">= " + value:
            raise ValueError(f"{key}: missing or mismatched canonical minimum")
        if not isinstance(witness, str) or not witness or witness not in evidence:
            raise ValueError(f"{key}: minimum witness outside its supporting quote")
        # A number alone cannot distinguish an exact release from an inclusive lower bound.
        number = re.escape(value)
        before = rf"(?:>=|≥|at least\b|almeno\b)[^;,∧<>=≥]*?(?<![\w.]){number}"
        after = rf"{number}\s*(?:\+|or (?:greater|later|higher|newer)|o (?:superiore|successiva))"
        if not re.fullmatch(rf"(?:{before}|{after})", witness, re.IGNORECASE):
            raise ValueError(f"{key}: citation does not express an inclusive minimum for {value}")
    cursor = 0
    for part in parts:
        if not part.strip() or part != part.strip() or "∧" in part or part.startswith(">="):
            raise ValueError(f"{key}: invalid qualifier fragment {part!r}")
        found = evidence.find(part, cursor)
        if found < 0:
            raise ValueError(f"{key}: qualifier not in source order in its supporting quote: {part!r}")
        cursor = found + len(part)
