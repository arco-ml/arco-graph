use arco_core::{Claim, Entity, SourceLocation};
use arco_doc::{
    ExtractionEvent, ExtractionProfile, Format, extract, extract_with_profile, extract_with_rules,
};

const MARKDOWN: &[u8] = b"The app sends requests over HTTP.

| Subject | Predicate | Object |
|---|---|---|
| work: First | cites | work: Second |
| work: First | cites | work: Second |

The app sends requests over HTTPS.";

#[test]
fn markdown_example_relations_remain_text_until_the_author_declares_them() {
    let text = b"````markdown
```
| Soggetto | Relazione | Oggetto |
| --- | --- | --- |
| attivita: esempio | produce | documento: bozza |
```
````

| Soggetto | Relazione | Oggetto |
| --- | --- | --- |
| attivita: collaudo | produce | documento: verbale |";
    let (segments, claims) = extract_with_profile(
        Format::Markdown,
        "Verbale",
        text,
        ExtractionProfile::Structural,
    )
    .unwrap();
    assert!(segments.iter().any(|s| s.text.contains("documento: bozza")));
    assert_eq!(claims.len(), 1);
    assert_eq!(claims[0].object.name, "verbale");
    assert_eq!(
        segments[claims[0].segment as usize].location,
        SourceLocation::Lines {
            first: 11,
            last: 11
        }
    );
}

#[test]
fn structural_preserves_repeated_typed_rows_and_physical_line_numbers() {
    let (segments, claims) = extract_with_profile(
        Format::Markdown,
        "Manual",
        MARKDOWN,
        ExtractionProfile::Structural,
    )
    .unwrap();
    assert_eq!(segments.len(), 6);
    assert_eq!(claims.len(), 2);
    for (claim, line) in claims.iter().zip([5, 6]) {
        assert_eq!(claim.subject.name, "First");
        assert_eq!(claim.predicate, "cites");
        assert_eq!(claim.object.name, "Second");
        assert_eq!(
            segments[claim.segment as usize].location,
            SourceLocation::Lines {
                first: line,
                last: line
            }
        );
    }
}

#[test]
fn callers_can_supply_independent_rules_without_changing_the_parser() {
    let (_, claims) = extract_with_rules(Format::Markdown, MARKDOWN, |event, claims| {
        if let ExtractionEvent::TextLine {
            text,
            segment,
            in_code_block: false,
        } = event
        {
            claims.push(Claim {
                subject: Entity {
                    kind: "document".into(),
                    name: "Manual".into(),
                },
                predicate: "quotes".into(),
                object: Entity {
                    kind: "text".into(),
                    name: text.into(),
                },
                segment,
            });
        }
    })
    .unwrap();
    let actual: Vec<_> = claims
        .iter()
        .map(|c| (c.predicate.as_str(), c.segment))
        .collect();
    assert_eq!(
        actual,
        [("quotes", 0), ("cites", 3), ("cites", 4), ("quotes", 5)]
    );
}

#[cfg(feature = "compatibility-profile")]
#[test]
fn default_preserves_legacy_mixed_claim_order_and_all_source_segments() {
    assert_eq!(
        ExtractionProfile::default(),
        ExtractionProfile::Compatibility
    );
    let (segments, claims) = extract(Format::Markdown, "Manual", MARKDOWN).unwrap();
    let (structural, _) = extract_with_profile(
        Format::Markdown,
        "Manual",
        MARKDOWN,
        ExtractionProfile::Structural,
    )
    .unwrap();
    assert_eq!(segments, structural);
    let actual: Vec<_> = claims
        .iter()
        .map(|c| (c.predicate.as_str(), c.segment))
        .collect();
    assert_eq!(
        actual,
        [
            ("documenta_protocollo", 0),
            ("cites", 3),
            ("cites", 4),
            ("documenta_protocollo", 5)
        ]
    );
}

#[cfg(not(feature = "compatibility-profile"))]
#[test]
fn structural_build_rejects_an_explicit_unavailable_profile() {
    assert_eq!(ExtractionProfile::default(), ExtractionProfile::Structural);
    assert_eq!(
        extract(Format::Markdown, "Manual", MARKDOWN)
            .unwrap()
            .1
            .len(),
        2
    );
    assert!(ExtractionProfile::Compatibility.validate().is_err());
    let error = extract_with_profile(
        Format::Markdown,
        "Manual",
        MARKDOWN,
        ExtractionProfile::Compatibility,
    )
    .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("compatibility-profile build feature")
    );
}
