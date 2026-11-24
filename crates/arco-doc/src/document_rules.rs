use std::collections::BTreeSet;

use arco_core::Claim;
use unicode_normalization::UnicodeNormalization;

use crate::extract::{claim, entity};

pub(crate) struct DocumentRules<'a> {
    title: &'a str,
    riba: bool,
    title_model: Option<&'a str>,
}

impl<'a> DocumentRules<'a> {
    pub(crate) fn new(title: &'a str, introduction: &str) -> Self {
        let normal = normalized(&format!("{title}\n{introduction}"));
        let words = words(&normal);
        let riba = words.contains(&"cbi")
            && (words.contains(&"riba") || words.windows(2).any(|pair| pair == ["ri", "ba"]));
        let title_model = title.split_whitespace().find(|word| is_model(word));
        Self {
            title,
            riba,
            title_model,
        }
    }

    pub(crate) fn extract(&self, text: &str, segment: u32, claims: &mut Vec<Claim>) {
        if is_contents_page(text) {
            return;
        }
        let normal = normalized(text);
        let words = words(&normal);
        let protocols: BTreeSet<_> = (0..words.len())
            .filter_map(|index| protocol_at(&words, index))
            .collect();
        for protocol in protocols {
            claims.push(claim(
                entity("documento_tecnico", self.title),
                "documenta_protocollo",
                entity("protocollo", protocol),
                segment,
            ));
        }
        if self.riba {
            record_roles(&words, segment, claims);
        }
        if let Some(model) = model_in_intro(&words).or(self.title_model) {
            pin_roles(&words, model, segment, claims);
        }
    }
}

fn is_contents_page(text: &str) -> bool {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(6)
        .any(|line| {
            ["Indice dei contenuti", "Table of contents"]
                .iter()
                .any(|heading| line.eq_ignore_ascii_case(heading))
        })
}

fn normalized(text: &str) -> String {
    text.lines()
        .filter(|line| !line.contains("....."))
        .flat_map(|line| line.nfkc().flat_map(char::to_lowercase).chain(['\n']))
        .collect()
}

fn words(text: &str) -> Vec<&str> {
    text.split(|ch: char| !ch.is_alphanumeric() && ch != '-' && ch != '_')
        .filter(|word| !word.is_empty())
        .collect()
}

fn protocol(word: &str) -> Option<&'static str> {
    Some(match word {
        "i2c" => "I2C",
        "spi" => "SPI",
        "uart" => "UART",
        "http" => "HTTP",
        "https" => "HTTPS",
        "tcp" => "TCP",
        "amqp" => "AMQP",
        "sse" => "SSE",
        "stdio" => "stdio",
        "websocket" => "WebSocket",
        _ => return None,
    })
}

fn protocol_at(words: &[&str], index: usize) -> Option<&'static str> {
    let (value, width) = match &words[index..] {
        ["i2", "c", ..] => ("I2C", 2),
        [word, ..] => (protocol(word)?, 1),
        [] => return None,
    };
    let before = &words[..index];
    let after = &words[index + width..];
    let explicit = matches!(
        before,
        [.., "interfaccia" | "protocollo" | "protocol" | "over"]
            | [.., "interfaccia", "di", "comunicazione"]
            | [.., "communication", "protocol", "such", "as"]
    ) || matches!(
        after,
        ["transport" | "protocol" | "interface", ..] | ["as", "the", "transport", ..]
    );

    let before = &before[before.len().saturating_sub(16)..];
    let listed = before
        .windows(4)
        .rposition(|prefix| prefix == ["communication", "protocol", "such", "as"])
        .is_some_and(|start| {
            before[start + 4..]
                .iter()
                .all(|word| protocol(word).is_some())
        });
    (explicit || listed).then_some(value)
}

fn record_roles(words: &[&str], segment: u32, claims: &mut Vec<Claim>) {
    let has = |needle: &[&str]| words.windows(needle.len()).any(|window| window == needle);
    let head = has(&["record", "di", "testa", "ib"])
        || has(&["record", "di", "testa", "codice", "fisso", "ib"])
        || (has(&["record", "1", "ib"])
            && has(&["record", "1", "è", "il", "record", "di", "testa"]));
    let tail = has(&["record", "di", "coda", "ef"])
        || has(&["record", "di", "coda", "codice", "fisso", "ef"])
        || has(&[
            "record",
            "di",
            "tipo",
            "ef",
            "è",
            "il",
            "record",
            "che",
            "chiude",
            "il",
            "tracciato",
        ]);
    for (asserted, predicate, code) in [
        (head, "ha_record_testata", "IB"),
        (tail, "ha_record_coda", "EF"),
    ] {
        if asserted {
            claims.push(claim(
                entity("tracciato", "RiBa CBI"),
                predicate,
                entity("tipo_record", code),
                segment,
            ));
        }
    }
}

fn is_model(word: &str) -> bool {
    let (letters, rest) = word.split_at(word.bytes().take_while(u8::is_ascii_alphabetic).count());
    let digits = rest.strip_prefix('-').unwrap_or(rest);
    letters.len() >= 2 && digits.len() >= 2 && digits.bytes().all(|ch| ch.is_ascii_digit())
}

fn model_in_intro<'a>(words: &[&'a str]) -> Option<&'a str> {
    let mut models = words.iter().enumerate().filter_map(|(index, word)| {
        is_model(word).then_some(*word).filter(|_| {
            matches!(
                &words[..index],
                [
                    ..,
                    "il" | "the",
                    "modulo" | "module" | "sensore" | "sensor" | "lettore" | "reader"
                ] | [
                    ..,
                    "il" | "the",
                    "modulo" | "module" | "sensore" | "sensor" | "lettore" | "reader",
                    _
                ]
            )
        })
    });
    let first = models.next()?;
    models.all(|model| model == first).then_some(first)
}

fn pin_roles(words: &[&str], model: &str, segment: u32, claims: &mut Vec<Claim>) {
    if !words.contains(&"pin") {
        return;
    }
    let mut definitions = BTreeSet::new();
    for index in 0..words.len() {
        let (pin, role) = match &words[index..] {
            ["pin", "centrale" | "intermedio", "è", name, rest @ ..]
            | ["pin", name, "-" | "è" | "is", rest @ ..]
            | ["dove" | "where" | "e" | "and", name, "è" | "is", rest @ ..] => (*name, rest),
            _ => continue,
        };
        if !matches!(pin, "vcc" | "gnd" | "data" | "nc" | "s" | "-") {
            continue;
        }
        let role = match role {
            ["è" | "is", rest @ ..] => rest,
            rest => rest,
        };
        let role = match role {
            ["fornisce", "energia", ..] | ["o", "alimentazione", ..] | ["power", "supply", ..] => {
                "alimentazione"
            }
            ["un", "pin", "di", "dati", ..] | ["data", "pin", ..] => "dati",
            ["un", "pin", "non", "connesso", ..] | ["not", "connected", ..] => "non connesso",
            ["pin", "di", "terra", ..]
            | ["un", "pin", "di", "terra", ..]
            | ["ground", "pin", ..] => "massa",
            ["uno", "stato", "di", "segnale", ..] | ["signal", "pin", ..] => "segnale",
            _ => continue,
        };
        definitions.insert((pin, role));
    }
    for (pin, role) in definitions {
        claims.push(claim(
            entity(
                "pin",
                format!(
                    "{}/{}",
                    model.to_ascii_uppercase(),
                    pin.to_ascii_uppercase()
                ),
            ),
            "ha_funzione_pin",
            entity("funzione_pin", role),
            segment,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn document_rules_distinguish_explicit_protocols_from_mentions() {
        let rules = DocumentRules::new("Monitor", "");
        let mut claims = Vec::new();
        rules.extract(
            "Transport requires setup. The device works over I²C. Earlier versions mention UART.\nInterfaccia SPI.................12",
            4,
            &mut claims,
        );
        assert_eq!(claims.len(), 1);
        assert_eq!(claims[0].predicate, "documenta_protocollo");
        assert_eq!(claims[0].object.name, "I2C");
        assert_eq!(claims[0].segment, 4);
    }

    #[test]
    fn protocol_citations_skip_indexes_and_accept_split_pdf_tokens() {
        let rules = DocumentRules::new("Device guide", "");
        let mut claims = Vec::new();
        rules.extract(
            "Device guide\nIndice dei contenuti\nInterfaccia SPI 10",
            2,
            &mut claims,
        );
        assert!(claims.is_empty());
        rules.extract(
            "I pin dell’interfaccia I2 C.\nSPI interface pins",
            9,
            &mut claims,
        );
        let names: Vec<_> = claims
            .iter()
            .map(|claim| claim.object.name.as_str())
            .collect();
        assert_eq!(names, ["I2C", "SPI"]);
        assert!(claims.iter().all(|claim| claim.segment == 9));
    }

    #[test]
    fn record_roles_require_the_riba_context() {
        let text = "record di testa codice fisso IB record di coda EF";
        let mut claims = Vec::new();
        DocumentRules::new("Other format", "").extract(text, 1, &mut claims);
        assert!(claims.is_empty());
        DocumentRules::new("Technical notes", "Specifiche Ri.Ba. CBI").extract(
            text,
            3,
            &mut claims,
        );
        assert_eq!(claims.len(), 2);
        assert!(claims.iter().all(|claim| claim.segment == 3));
    }

    #[test]
    fn pin_roles_require_both_model_and_assertion() {
        let mut claims = Vec::new();
        let context = DocumentRules::new("Specifica AB123", "");
        context.extract("Pin GND a J5. Pin DATA - è un pin di dati.", 2, &mut claims);
        assert_eq!(claims.len(), 1);
        assert_eq!(claims[0].subject.name, "AB123/DATA");
        assert_eq!(claims[0].object.name, "dati");
        DocumentRules::new("Senza modello", "").extract(
            "Pin DATA - è un pin di dati.",
            2,
            &mut claims,
        );
        assert_eq!(claims.len(), 1);
    }
}
