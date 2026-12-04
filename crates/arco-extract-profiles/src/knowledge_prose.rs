use crate::{Claim, claim, entity};

/// Split a single quoted name without normalizing the name itself.
fn named_part(input: &str) -> Option<(&str, &str, &str)> {
    let start = input.find(['«', '"', '‹', '“'])?;
    let (prefix, quoted) = input.split_at(start);
    let open = quoted.chars().next()?;
    let close = match open {
        '«' => '»',
        '‹' => '›',
        '“' => '”',
        _ => '"',
    };
    let (name, suffix) = quoted[open.len_utf8()..].split_once(close)?;
    let name = name.trim();
    (!name.is_empty() && !name.contains(['«', '»', '‹', '›', '“', '”', '"']))
        .then_some((prefix, name, suffix))
}

/// Only accept a whole affirmative declaration, with both endpoints explicitly named.
pub(crate) fn extract(line: &str, segment: u32) -> Option<Claim> {
    let (intro, subject, tail) = named_part(line)?;
    let (verb, object, end) = named_part(tail)?;
    if end.trim_end() != "." {
        return None;
    }
    let (source_kind, predicate, target_kind) = match (intro, verb) {
        (
            "L’argomento " | "L'argomento ",
            " ha motivato l’attività " | " ha motivato l'attività ",
        ) => ("argomento", "motiva", "attivita"),
        ("L’attività " | "L'attività ", " ha prodotto il documento ") => {
            ("attivita", "produce", "documento")
        }
        ("Il documento ", " propone la soluzione ") => ("documento", "propone", "soluzione"),
        ("Il documento ", " conferma con esito positivo la soluzione ") => {
            ("documento", "verifica", "soluzione")
        }
        _ => return None,
    };
    Some(claim(
        entity(source_kind, subject),
        predicate,
        entity(target_kind, object),
        segment,
    ))
}
