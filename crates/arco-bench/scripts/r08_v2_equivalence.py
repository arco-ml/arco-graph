"""Semantic safeguards on top of the four-token surface rule for the v2 bank."""
import re
import unicodedata


# These introduce a noun or a conditional clause. "Only", negation and
# comparatives deliberately carry meaning; they cannot be discarded as padding.
FRAMING = set("""
il lo la i gli le l un una uno di del dello della dell dei degli delle da dal
dalla dall in nel nella nell per con su a al alla e se quando qualora cui caso
the a an of to for by with in and if when where
""".split())
PUNCTUATION = set('.,;:\'’"«»“”()')
POLARITY_OR_SCOPE = set("""
non senza né eccetto salvo escluso tranne mai solo soltanto unicamente esclusivamente
obbligatorio obbligatoria opzionale facoltativo facoltativa prima dopo almeno
oltre sopra sotto massimo minima minimo massima maggiore minore superiore
inferiore tutti tutte ogni ciascun ciascuna nessun nessuna
no not cannot never nor without unless except excluding only solely exclusively
optional mandatory required forbidden before after until since above below through
least most greater smaller fewer less more higher lower minimum maximum all each every
""".split())
COMPARISON_SYMBOLS = {"<", ">", "=", "≥", "≤", "+", "−", "-", "∧", "∨", "!", "/"}
MINIMUM = re.compile(r"(?:(?:version|versione)\s+)?(?:>=|≥)\s*([0-9][A-Za-z0-9._-]*)")


def words(value):
    return re.findall(r"\w+|[^\w\s]", unicodedata.normalize("NFC", value.strip()))


def extra_tokens(a, b):
    """Called after Claude's containment rule succeeded, so one sequence includes the other."""
    short, long = sorted((a, b), key=len)
    for i in range(len(long) - len(short) + 1):
        if long[i:i + len(short)] == short:
            return long[:i] + long[i + len(short):]
    raise ValueError("equivalence requires a contiguous shared token sequence")


def purely_framing(extra):
    lex = [w.casefold() for w in extra if w not in PUNCTUATION]
    # The published review treats these noun introductions as harmless variants
    # (e.g. "il possesso di una licenza" and "licenza").
    remaining = " ".join(lex)
    for wrapper in ("possesso di", "possession of"):
        remaining = re.sub(rf"\b{wrapper}\b", "", remaining)
    return all(w in FRAMING for w in remaining.split())


def significant_identifier(token):
    return ("_" in token or any(c.isdigit() for c in token) or token.isupper()
            or any(c.isupper() for c in token[1:]))


def endpoint_equivalent(pred, gold, other, source_text, equivalent_func):
    """Allow ordinary attested expansions; separately named IDs and negation are meaningful."""
    if not equivalent_func(pred, gold, other):
        return False
    a, b = words(pred), words(gold)
    extra = extra_tokens(a, b)
    if purely_framing(extra):
        return True
    content = [w for w in extra if w.casefold() not in FRAMING and w not in PUNCTUATION]
    if any(w.casefold() in POLARITY_OR_SCOPE or w in COMPARISON_SYMBOLS or significant_identifier(w)
           for w in content):
        return False
    if {w.casefold() for w in extra} & {"and", "or", "e", "o", "oppure"}:
        return False
    # A substantive expansion must actually occur around the matched endpoint
    # in the passage. This is a conservative boundary heuristic, not paraphrase inference.
    longest = max((a, b), key=len)
    source = words(source_text)
    return any(source[i:i + len(longest)] == longest for i in range(len(source) - len(longest) + 1))


def conditions_equivalent(pred, gold, other, equivalent_func, max_extra_tokens=4):
    """A condition is a conjunction in source order. Every restriction must survive."""
    if pred is None or gold is None:
        return pred is gold
    expected, actual = gold.split(" ∧ "), pred.split(" ∧ ")
    if len(actual) != len(expected):
        return False
    boundary_tokens = 0
    for candidate, reference in zip(actual, expected):
        minimum = MINIMUM.fullmatch(reference)
        if minimum:
            asserted = MINIMUM.fullmatch(candidate)
            if not asserted or asserted[1] != minimum[1]:
                return False
            boundary_tokens += abs(len(words(candidate)) - len(words(reference)))
        else:
            if not equivalent_func(candidate, reference, other):
                return False
            extra = extra_tokens(words(candidate), words(reference))
            if not purely_framing(extra):
                return False
            boundary_tokens += len(extra)
    return boundary_tokens <= max_extra_tokens
