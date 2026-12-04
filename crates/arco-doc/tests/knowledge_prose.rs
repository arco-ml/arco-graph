#![cfg(feature = "compatibility-profile")]

use arco_core::SourceLocation;
use arco_doc::{ExtractionProfile, Format, extract_with_profile};

#[test]
fn affirmative_declarations_in_minutes_preserve_roles_names_and_source_lines() {
    let minutes = concat!(
        "Verbale della riunione\n\n",
        "L’argomento «Umidità» ha motivato l'attività «Misura d’ingresso».\n",
        "L'attività \"Misura d’ingresso\" ha prodotto il documento \"Rapporto Z\".\n",
        "Il documento ‹Rapporto Z› propone la soluzione ‹Filtro M›.\n",
        "Il documento “Esito Z” conferma con esito positivo la soluzione “Filtro M”.\n"
    );
    for format in [Format::Markdown, Format::Text] {
        let (segments, claims) = extract_with_profile(
            format,
            "Verbale",
            minutes.as_bytes(),
            ExtractionProfile::Compatibility,
        )
        .unwrap();
        let edges: Vec<_> = claims
            .iter()
            .map(|edge| {
                (
                    edge.subject.kind.as_str(),
                    edge.subject.name.as_str(),
                    edge.predicate.as_str(),
                    edge.object.kind.as_str(),
                    edge.object.name.as_str(),
                )
            })
            .collect();
        assert_eq!(
            edges,
            [
                (
                    "argomento",
                    "Umidità",
                    "motiva",
                    "attivita",
                    "Misura d’ingresso"
                ),
                (
                    "attivita",
                    "Misura d’ingresso",
                    "produce",
                    "documento",
                    "Rapporto Z"
                ),
                (
                    "documento",
                    "Rapporto Z",
                    "propone",
                    "soluzione",
                    "Filtro M"
                ),
                ("documento", "Esito Z", "verifica", "soluzione", "Filtro M"),
            ]
        );
        for (edge, line) in claims.iter().zip(3..=6) {
            assert_eq!(
                segments[edge.segment as usize].location,
                SourceLocation::Lines {
                    first: line,
                    last: line
                }
            );
        }
        assert!(
            extract_with_profile(
                format,
                "Verbale",
                minutes.as_bytes(),
                ExtractionProfile::Structural
            )
            .unwrap()
            .1
            .is_empty()
        );
    }
}

#[test]
fn mentions_hypotheses_failed_checks_and_markdown_examples_never_assert_a_solution() {
    let minutes = concat!(
        "Il documento «A» non propone la soluzione «B».\n",
        "Se il documento «A» propone la soluzione «B», discuterne domani.\n",
        "Il documento «A» propone la soluzione «B» se il test riesce.\n",
        "Il documento «A» propone la soluzione «B»?\n",
        "Secondo il relatore: Il documento «A» propone la soluzione «B».\n",
        "Il documento «A» cita la soluzione «B».\n",
        "Il documento «A» riporta il collaudo della soluzione «B».\n",
        "Il documento «A» registra un esito negativo per la soluzione «B».\n",
        "Il documento «A» conferma con esito positivo la soluzione «».\n",
        "> Il documento «A» propone la soluzione «B».\n",
        "    Il documento «A» propone la soluzione «B».\n",
        "````text\n```\nIl documento «A» conferma con esito positivo la soluzione «B».\n````\n"
    );
    let (segments, claims) = extract_with_profile(
        Format::Markdown,
        "Verbale",
        minutes.as_bytes(),
        ExtractionProfile::Compatibility,
    )
    .unwrap();
    assert!(!segments.is_empty());
    assert!(claims.is_empty(), "{claims:?}");
}
