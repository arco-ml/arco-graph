use arco_proto::NormTextRecord;
use unicode_normalization::UnicodeNormalization;

/// The NFC spelling used by the vault for labels, including native predicates.
pub fn canonical_label(value: &str) -> String {
    value.nfc().collect()
}

pub(crate) fn normalized(kind: &str, original: &[u8]) -> Option<([u8; 32], NormTextRecord)> {
    let utf8 = std::str::from_utf8(original).ok()?;
    let without_bom = utf8.strip_prefix('\u{feff}').unwrap_or(utf8);
    let line_endings = without_bom.replace("\r\n", "\n").replace('\r', "\n");
    let body = line_endings
        .split('\n')
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join("\n");
    let record = NormTextRecord {
        kind: kind.to_owned(),
        canonical_title: String::new(),
        normalized_body: canonical_label(&body),
    };
    let mut hash = blake3::Hasher::new();
    for field in [
        &record.kind,
        &record.canonical_title,
        &record.normalized_body,
    ] {
        hash.update(&(field.len() as u64).to_be_bytes());
        hash.update(field.as_bytes());
    }
    Some((*hash.finalize().as_bytes(), record))
}
