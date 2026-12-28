//! G8: the form of a finding (chapter 6 of the layers contract), checked when it is written.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::knowledge_forbidden::{DeclaredSecret, find, forbidden, shown};
use crate::layer::Finding;

/// The field of a finding that only the program writes: `automatic` when a proposal entered
/// without a person, `approved` after a review. A finding without it reads as `automatic`.
pub const APPROVAL: &str = "approval";
/// The approval with who gave it and when: all written only by the program.
pub const APPROVAL_FIELDS: [&str; 3] = [APPROVAL, "approved_by", "approved_at"];

const PREFIX: &str = "finding/";

/// A value as the key holds it, only in lower case: words of letters, digits and dots joined
/// by single hyphens, none of them `by`. Anything else has no form in a key: replacing
/// characters would give two different values the same key, and a note would take the place
/// of another.
fn in_key(value: &Value) -> Option<String> {
    let text = match value {
        Value::Null => return None,
        Value::String(text) => text.to_lowercase(),
        other => other.to_string(),
    };
    text.split('-')
        .all(|word| {
            !word.is_empty()
                && word != "by"
                && word
                    .chars()
                    .all(|c| matches!(c, 'a'..='z' | '0'..='9' | '.'))
        })
        .then_some(text)
}

/// What a key of a document means in a layer. It is decided here and nowhere else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyKind {
    /// `finding/…`, written as it is.
    Finding,
    /// Anything that has nothing to do with findings.
    Other,
    /// It reads like a finding without being one: a vault of a layer refuses it.
    Disguised,
}

/// The kind of `key`, a key as the vault holds it.
pub fn key_kind(key: &str) -> KeyKind {
    let drawn = skeleton(key);
    // What is left without every letter outside ASCII: whatever a reader may not see, whether
    // Unicode calls it invisible or not, hides nothing from this second reading.
    let ascii: String = drawn.chars().filter(char::is_ascii).collect();
    let (drawn, ascii) = (bare(&drawn), bare(&ascii));
    if !drawn.starts_with(PREFIX) && !ascii.starts_with(PREFIX) {
        return if drawn_like_prefix(drawn) {
            KeyKind::Disguised
        } else {
            KeyKind::Other
        };
    }
    let plain = key.strip_prefix(PREFIX).is_some_and(|rest| {
        !rest.starts_with('/')
            && !rest.contains("//")
            && rest
                .chars()
                .all(|c| c.is_ascii_graphic() && !matches!(c, '%' | '\\' | ':'))
    });
    if plain {
        KeyKind::Finding
    } else {
        KeyKind::Disguised
    }
}

/// `rest` without what may stand before the name of a finding, in any order and however many
/// times: a slash, `./`, the wrapping of the knowledge folder, an owner.
fn bare(mut rest: &str) -> &str {
    loop {
        let next = rest
            .strip_prefix('/')
            .or_else(|| rest.strip_prefix("./"))
            .or_else(|| rest.strip_prefix("documento/"))
            .or_else(|| {
                rest.split_once(':')
                    .filter(|(owner, _)| !owner.contains('/'))
                    .map(|(_, after)| after)
            });
        match next {
            Some(shorter) => rest = shorter,
            None => return rest,
        }
    }
}

/// Another alphabet's letters, or another slash, where `finding/` would stand.
fn drawn_like_prefix(rest: &str) -> bool {
    let (mut plain, mut other) = (0, 0);
    let mut letters = rest.chars();
    for wanted in PREFIX.chars() {
        match letters.next() {
            Some(c) if c == wanted => plain += 1,
            Some(c) if !c.is_ascii() => other += 1,
            _ => return false,
        }
    }
    other > 0 && plain >= 4
}

/// The form in which two keys drawn alike are the same: percent decoded, lower case, full
/// width and accented letters plain, no blank or invisible character, one `/` at a time.
fn skeleton(key: &str) -> String {
    let mut bytes = key.as_bytes().to_vec();
    loop {
        let mut decoded = Vec::with_capacity(bytes.len());
        let mut at = 0;
        while at < bytes.len() {
            let pair = (bytes[at] == b'%')
                .then(|| bytes.get(at + 1..at + 3))
                .flatten()
                .and_then(|pair| std::str::from_utf8(pair).ok())
                .filter(|pair| pair.bytes().all(|b| b.is_ascii_hexdigit()))
                .and_then(|pair| u8::from_str_radix(pair, 16).ok());
            match pair {
                Some(byte) => {
                    decoded.push(byte);
                    at += 3;
                }
                None => {
                    decoded.push(bytes[at]);
                    at += 1;
                }
            }
        }
        if decoded.len() == bytes.len() {
            break;
        }
        bytes = decoded;
    }
    let mut out = String::new();
    for c in String::from_utf8_lossy(&bytes).chars() {
        if c.is_whitespace()
            || c.is_control()
            || matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{2060}'..='\u{2064}' | '\u{feff}')
        {
            continue;
        }
        let c = match c {
            '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
            '\\' => '/',
            other => other,
        };
        if c == '\u{fb01}' {
            out.push_str("fi");
            continue;
        }
        for c in c.to_lowercase() {
            let c = match c {
                'à'..='å' => 'a',
                'ç' => 'c',
                'è'..='ë' => 'e',
                'ì'..='ï' => 'i',
                'ñ' => 'n',
                'ò'..='ö' | 'ø' => 'o',
                'ù'..='ü' => 'u',
                'ý' | 'ÿ' => 'y',
                // A combining accent adds nothing to the letter before it.
                '\u{300}'..='\u{36f}' => continue,
                other => other,
            };
            if c != '/' || !(out.is_empty() || out.ends_with('/')) {
                out.push(c);
            }
        }
    }
    out
}

fn key_rule(key: &str, text: impl std::fmt::Display) -> crate::Result<()> {
    Err(format!("key_rule: note {}: {text}", shown(key)).into())
}

/// Refuses a finding that does not follow `rules`. A key outside `finding/` is not a finding.
pub fn check_finding(
    rules: &Finding,
    key: &str,
    title: &str,
    text: &str,
    fields: &BTreeMap<String, Value>,
    declared: &[DeclaredSecret],
) -> crate::Result<()> {
    match key_kind(key) {
        KeyKind::Other => return Ok(()),
        KeyKind::Disguised => {
            return key_rule(
                key,
                "it reads like a finding without being one: finding/<name>",
            );
        }
        KeyKind::Finding => {}
    }
    let mut found = Vec::new();
    for (place, value) in [("key", key), ("title", title), ("text", text)] {
        if let Some(kind) = forbidden(value, declared) {
            found.push((place.to_owned(), kind));
        }
    }
    let fields_value = Value::Object(fields.clone().into_iter().collect());
    find(&fields_value, "", declared, &rules.names, &mut found);
    if let Some((field, kind)) = found.first() {
        return Err(format!("forbidden_text: note {} field {field}: {kind}", shown(key)).into());
    }
    // A layer that declares no condition says nothing about the keys of its findings.
    if rules.conditions.is_empty() {
        return Ok(());
    }
    let allowed = |c: char| matches!(c, 'a'..='z' | '0'..='9' | '.' | '-');
    let Some(rest) = key
        .strip_prefix(PREFIX)
        .filter(|rest| rest.chars().all(allowed))
    else {
        return key_rule(
            key,
            "lower case letters, digits, dots and hyphens after finding/",
        );
    };
    let form = "words of letters, digits and dots joined by single hyphens, none of them by";
    let mut conditions = Vec::new();
    for name in &rules.conditions {
        let Some(value) = fields.get(name).filter(|value| !value.is_null()) else {
            return key_rule(key, format!("the condition {name} is missing"));
        };
        let Some(value) = in_key(value) else {
            return key_rule(
                key,
                format!("the condition {name} cannot be in a key: {form}"),
            );
        };
        conditions.push(value);
    }
    // Two hyphens between conditions: no value holds them, so different values differ.
    let start = format!("{}-by-", conditions.join("--"));
    let by = match fields.get("machine").filter(|value| !value.is_null()) {
        Some(machine) => {
            let Some(machine) = in_key(machine) else {
                return key_rule(key, format!("machine cannot be in a key: {form}"));
            };
            rest == format!("{start}{machine}")
        }
        None => rest
            .strip_prefix(&start)
            .is_some_and(|by| in_key(&Value::String(by.to_owned())).is_some()),
    };
    if by {
        return Ok(());
    }
    key_rule(
        key,
        format!("the key does not say its fields: expected {PREFIX}{start}<machine>"),
    )
}

#[cfg(test)]
mod tests {
    use super::{KeyKind, key_kind};

    #[test]
    fn a_key_drawn_like_a_finding_is_not_taken_for_one_nor_for_another() {
        for key in [
            "finding/b60--qwen2.5-by-pca",
            "finding/Qwen2.5",
            "finding/a/b",
        ] {
            assert_eq!(key_kind(key), KeyKind::Finding, "{key}");
        }
        for key in [
            "nota",
            "plan/task/E-1",
            "findings/x",
            "documento/nota",
            "hw:persona/Marco",
            "città/Łódź",
            "Note di Łukasz",
            "файл/один",
        ] {
            assert_eq!(key_kind(key), KeyKind::Other, "{key}");
        }
        for key in [
            "hw:finding/x",
            "ken:finding/x",
            "hw:documento/finding/x",
            "hw:documento/hw:documento/finding/x",
            "hw:hw:finding/x",
            "Finding/x",
            "FINDING/x",
            " finding/x",
            "finding /x",
            "find ing/x",
            "finding/x y",
            "finding//x",
            "/finding/x",
            "./finding/x",
            "finding\\x",
            "finding%2Fx",
            "finding%252Fx",
            "%66inding/x",
            "finding/%2e%2e",
            "finding/x:y",
            "findíng/x",
            "f\u{456}nding/x",
            "finding\u{2215}x",
            "\u{fb01}nding/x",
            "\u{ff46}inding/x",
            "finding\u{ff0f}x",
            "hw\u{ff1a}finding/x",
            "fin\u{200b}ding/x",
            "\u{feff}finding/x",
            "documento/finding/x",
            "documento/hw:finding/x",
            "documento/documento/hw:finding/x",
            "/hw:/documento/./finding/x",
            "fin\u{fe0f}ding/x",
            "fin\u{202e}ding/x",
            "fin\u{2066}ding/x",
            "fin\u{e0041}ding/x",
            "\u{3164}finding/x",
            "find\u{180e}ing/x",
            "finding\u{34f}/x",
            "\u{2800}finding/x",
            "docu\u{fe0f}mento/finding/x",
            "hw\u{202e}:finding/x",
            "documento\u{3164}/hw:finding/x",
        ] {
            assert_eq!(key_kind(key), KeyKind::Disguised, "{key:?}");
        }
    }
}
