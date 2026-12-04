use arco_core::{DocumentReference, DocumentTarget};
use arco_doc::{DocumentLinkProfile, markdown_document_links};

#[test]
fn real_markdown_syntax_uses_only_explicit_textual_references_and_physical_lines() {
    let links = markdown_document_links(
        "laboratorio/Turni/index.md",
        include_str!("fixtures/document-rinvii.md"),
        DocumentLinkProfile::Structural,
    );
    let wiki = |name| DocumentTarget::Alias(format!("wiki/laboratorio/{name}"));
    let key = |path| DocumentTarget::Key(format!("laboratorio/{path}"));
    let mut expected = vec![
        (6, key("procedura di base.md")),
        (6, wiki("Sicurezza")),
        (7, wiki("Sicurezza")),
        (8, key("Tecnica/Controlli.md")),
        (8, key("Turni/Verifiche.md")),
        (9, key("procedura di base.md")),
        (22, key("procedura di base.md")),
        (23, key("Scheda_(A).md")),
        (23, key("Scheda#1.md")),
    ];
    expected.sort();
    assert_eq!(
        links.references,
        expected
            .into_iter()
            .map(|(line, target)| DocumentReference { line, target })
            .collect::<Vec<_>>()
    );
    assert_eq!(links.aliases, vec!["wiki/laboratorio/index"]);
}

#[test]
fn tldr_requires_matching_command_heading_summary_and_opt_in() {
    let text = "\u{feff}# magick compare\r\n\r\n> See `magick`, `gst-launch-1.0`, `magick convert` and `magick`.\r\n> Flags `--help` and `magick -debug` are examples.\r\n\r\n- Run an example:\r\n\r\n`vlc`\r\n\r\n> Later quote: `mpv`.\r\n";
    let key = "tldr/pages/magick-compare.md";
    let enabled = markdown_document_links(key, text, DocumentLinkProfile::Tldr);
    assert_eq!(enabled.references.len(), 3);
    for name in ["magick", "gst-launch-1.0", "magick-convert"] {
        assert!(enabled.references.contains(&DocumentReference {
            line: 3,
            target: DocumentTarget::Key(format!("tldr/pages/{name}.md"))
        }));
    }
    assert!(
        markdown_document_links(key, text, DocumentLinkProfile::Structural)
            .references
            .is_empty()
    );
    assert!(
        markdown_document_links("tldr/pages/other.md", text, DocumentLinkProfile::Tldr)
            .references
            .is_empty()
    );
}

#[test]
fn unqualified_titles_use_the_publication_namespace_and_normalize_unicode() {
    let profile = DocumentLinkProfile::Structural;
    let reference = markdown_document_links("uno/a/indice.md", "[[Cafe\u{301}.md]]", profile);
    let a = markdown_document_links("uno/b/Café.md", "", profile);
    let b = markdown_document_links("uno/c/Café.md", "", profile);
    let c = markdown_document_links("due/b/Café.md", "", profile);
    assert_eq!(
        reference.references[0].target,
        DocumentTarget::Alias(a.aliases[0].clone())
    );
    assert_eq!(a.aliases, b.aliases);
    assert_ne!(a.aliases, c.aliases);
    assert!(
        markdown_document_links(
            "unico.md",
            "[oltre](../altro.md) [me](./unico.md) [privato](%2Fetc%2Fa)",
            profile
        )
        .references
        .is_empty()
    );
}

#[test]
fn publication_boundaries_hold_after_decoding_and_namespaces_are_unambiguous() {
    let profile = DocumentLinkProfile::Structural;
    let source = "standards:eu/manuali/Parte 1.md";
    let parsed = markdown_document_links(
        source,
        "[altrove](%2e%2e/%2e%2e/privato/a.md) [rete](%2F%2Fhost/a.md) [drive](C%3A/x.md)\n[nel fascicolo](../norme/Art.%202.pdf#page=3) e [due punti](./nota%3Aeditoriale.md)\n[[Qualità|titolo: con separatore]]",
        profile,
    );
    assert_eq!(parsed.references.len(), 3);
    for key in [
        "standards:eu/norme/Art. 2.pdf",
        "standards:eu/manuali/nota:editoriale.md",
    ] {
        assert!(parsed.references.contains(&DocumentReference {
            target: DocumentTarget::Key(key.into()),
            line: 2
        }));
    }
    let same = markdown_document_links("standards:eu/articoli/Qualità.md", "", profile);
    let other = markdown_document_links("standards/eu/Qualità.md", "", profile);
    assert_eq!(
        parsed.references[2].target,
        DocumentTarget::Alias(same.aliases[0].clone())
    );
    assert_ne!(same.aliases, other.aliases);
    assert!(
        markdown_document_links("../non-canonica.md", "[[Nome]]", profile)
            .aliases
            .is_empty()
    );
}
