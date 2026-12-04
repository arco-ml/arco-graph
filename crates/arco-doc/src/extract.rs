use std::{io::Cursor, path::Path};

use arco_core::{Claim, Entity, Segment, SourceLocation};
use arco_proto::ExtractionEvent;
use calamine::Reader;
use serde::{Deserialize, Serialize};

use crate::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Markdown,
    Text,
    Pdf,
    Spreadsheet,
}

impl Format {
    pub fn for_path(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "md" | "markdown" => Some(Self::Markdown),
            "txt" => Some(Self::Text),
            "pdf" => Some(Self::Pdf),
            "xlsx" | "xls" | "xlsb" | "ods" => Some(Self::Spreadsheet),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtractionProfile {
    #[cfg_attr(feature = "compatibility-profile", default)]
    Compatibility,
    #[cfg_attr(not(feature = "compatibility-profile"), default)]
    Structural,
}

#[cfg(not(feature = "compatibility-profile"))]
const MISSING_COMPATIBILITY: &str =
    "compatibility extraction requires the compatibility-profile build feature";

impl ExtractionProfile {
    /// Reject configuration for rules that are unavailable in this build.
    pub fn validate(self) -> Result<()> {
        #[cfg(not(feature = "compatibility-profile"))]
        if self == Self::Compatibility {
            return Err(MISSING_COMPATIBILITY.into());
        }
        Ok(())
    }
}

pub fn extract(format: Format, title: &str, bytes: &[u8]) -> Result<(Vec<Segment>, Vec<Claim>)> {
    extract_with_profile(format, title, bytes, ExtractionProfile::default())
}

pub fn extract_with_profile(
    format: Format,
    title: &str,
    bytes: &[u8],
    profile: ExtractionProfile,
) -> Result<(Vec<Segment>, Vec<Claim>)> {
    match profile {
        ExtractionProfile::Structural => extract_with_rules(format, bytes, |_, _| {}),
        #[cfg(feature = "compatibility-profile")]
        ExtractionProfile::Compatibility => {
            let mut rules = arco_extract_profiles::CompatibilityRules::new(title);
            extract_with_rules(format, bytes, |event, claims| rules.observe(event, claims))
        }
        #[cfg(not(feature = "compatibility-profile"))]
        ExtractionProfile::Compatibility => {
            Err(format!("{title:?}: {MISSING_COMPATIBILITY}").into())
        }
    }
}

/// Parse the original and its explicit relation tables. A caller can append
/// supplemental claims as each event arrives, citing its zero-based segment.
pub fn extract_with_rules(
    format: Format,
    bytes: &[u8],
    mut rules: impl FnMut(ExtractionEvent<'_>, &mut Vec<Claim>),
) -> Result<(Vec<Segment>, Vec<Claim>)> {
    match format {
        Format::Markdown | Format::Text => {
            extract_text(format, std::str::from_utf8(bytes)?, &mut rules)
        }
        Format::Pdf => extract_pdf(bytes, &mut rules),
        Format::Spreadsheet => extract_workbook(bytes, &mut rules),
    }
}

fn explicit_relations_header(row: &[&str]) -> bool {
    matches!(
        row,
        [
            "Subject" | "Soggetto",
            "Predicate" | "Relazione",
            "Object" | "Oggetto",
            ..
        ]
    )
}

fn explicit_relation(row: &[&str], segment: u32) -> Option<Claim> {
    let [subject, predicate, object, ..] = row else {
        return None;
    };
    let subject = parse_entity(subject)?;
    let object = parse_entity(object)?;
    (!predicate.trim().is_empty() && !predicate.trim().starts_with('-')).then(|| Claim {
        subject,
        predicate: (*predicate).into(),
        object,
        segment,
    })
}

// This explicit table schema disambiguates entity kinds across documents.
fn parse_entity(value: &str) -> Option<Entity> {
    let (kind, name) = value.split_once(':')?;
    let kind = kind.trim();
    let name = name.trim();
    (!kind.is_empty() && !name.is_empty()).then(|| Entity {
        kind: kind.into(),
        name: name.into(),
    })
}

fn cells(line: &str) -> Vec<&str> {
    line.trim()
        .trim_matches('|')
        .split('|')
        .map(str::trim)
        .collect()
}

fn markdown_fence(line: &str) -> Option<(u8, usize)> {
    let marker = *line.as_bytes().first()?;
    if !matches!(marker, b'`' | b'~') {
        return None;
    }
    let width = line.bytes().take_while(|byte| *byte == marker).count();
    (width >= 3).then_some((marker, width))
}

fn extract_text(
    format: Format,
    text: &str,
    rules: &mut impl FnMut(ExtractionEvent<'_>, &mut Vec<Claim>),
) -> Result<(Vec<Segment>, Vec<Claim>)> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut segments = Vec::new();
    let mut claims = Vec::new();
    rules(ExtractionEvent::TextDocument(text), &mut claims);
    let mut code_fence = None;
    let mut table_relations = false;
    for (index, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            table_relations = false;
            rules(ExtractionEvent::Blank, &mut claims);
            continue;
        }
        let segment = u32::try_from(segments.len())?;
        let at = u32::try_from(index + 1)?;
        segments.push(Segment {
            location: SourceLocation::Lines {
                first: at,
                last: at,
            },
            text: line.into(),
        });
        let leading = line.trim_start();
        let fence = if format == Format::Markdown {
            markdown_fence(leading)
        } else {
            None
        };
        let in_code_block = code_fence.is_some() || fence.is_some();
        match (code_fence, fence) {
            (None, Some(fence)) => code_fence = Some(fence),
            (Some((open, width)), Some((close, n)))
                if open == close && n >= width && leading[n..].trim().is_empty() =>
            {
                code_fence = None;
            }
            _ => {}
        }
        if format == Format::Markdown && !in_code_block && leading.starts_with('|') {
            let row = cells(line);
            if explicit_relations_header(&row) {
                table_relations = true;
            } else if table_relations && let Some(relation) = explicit_relation(&row, segment) {
                claims.push(relation);
            }
            rules(
                ExtractionEvent::MarkdownRow {
                    cells: &row,
                    segment,
                    explicit_table: table_relations,
                },
                &mut claims,
            );
        } else {
            table_relations = false;
            rules(
                ExtractionEvent::TextLine {
                    text: line,
                    segment,
                    in_code_block,
                },
                &mut claims,
            );
        }
    }
    Ok((segments, claims))
}

fn extract_pdf(
    bytes: &[u8],
    rules: &mut impl FnMut(ExtractionEvent<'_>, &mut Vec<Claim>),
) -> Result<(Vec<Segment>, Vec<Claim>)> {
    let pages =
        match std::panic::catch_unwind(|| pdf_extract::extract_text_from_mem_by_pages(bytes)) {
            Ok(Ok(pages)) => pages,
            _ => poppler_pages(bytes)?,
        };
    let mut segments = Vec::new();
    let mut claims = Vec::new();
    rules(ExtractionEvent::PdfDocument(&pages), &mut claims);
    for (page, text) in pages.into_iter().enumerate() {
        let segment = u32::try_from(segments.len())?;
        let mut explicit_table = false;
        for line in text.lines() {
            let line = line.trim();
            if line.contains('|') {
                let row = cells(line);
                if explicit_relations_header(&row) {
                    explicit_table = true;
                } else if explicit_table && let Some(relation) = explicit_relation(&row, segment) {
                    claims.push(relation);
                }
            } else if !line.is_empty() {
                explicit_table = false;
            }
            rules(
                ExtractionEvent::PdfLine {
                    text: line,
                    segment,
                },
                &mut claims,
            );
        }
        rules(
            ExtractionEvent::PdfPage {
                text: &text,
                segment,
            },
            &mut claims,
        );
        segments.push(Segment {
            location: SourceLocation::Page(u32::try_from(page + 1)?),
            text,
        });
    }
    Ok((segments, claims))
}

fn poppler_pages(bytes: &[u8]) -> Result<Vec<String>> {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let mut child = Command::new("pdftotext")
        .args(["-q", "-", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("PDF parser failed and pdftotext is unavailable: {error}"))?;
    let mut input = child.stdin.take().ok_or("missing PDF converter input")?;
    let output = std::thread::scope(|scope| -> Result<Vec<u8>> {
        let writer = scope.spawn(move || input.write_all(bytes));
        let output = child.wait_with_output()?;
        if !output.status.success() {
            return Err("PDF extraction failed in both parsers".into());
        }
        writer
            .join()
            .map_err(|_| "PDF converter input worker failed")??;
        Ok(output.stdout)
    })?;
    let text = String::from_utf8(output)?;
    Ok(text
        .trim_end_matches(char::from(12))
        .split(char::from(12))
        .map(str::to_owned)
        .collect())
}

fn extract_workbook(
    bytes: &[u8],
    rules: &mut impl FnMut(ExtractionEvent<'_>, &mut Vec<Claim>),
) -> Result<(Vec<Segment>, Vec<Claim>)> {
    let mut workbook = calamine::open_workbook_auto_from_rs(Cursor::new(bytes))?;
    let mut segments = Vec::new();
    let mut claims = Vec::new();
    for sheet in workbook.sheet_names() {
        let range = workbook.worksheet_range(&sheet)?;
        let start = range.start().map_or(0, |(row, _)| row);
        let mut explicit_table = false;
        rules(ExtractionEvent::Sheet(&sheet), &mut claims);
        for (index, row) in range.rows().enumerate() {
            let values: Vec<String> = row.iter().map(ToString::to_string).collect();
            let values: Vec<&str> = values.iter().map(|value| value.trim()).collect();
            if values.iter().all(|value| value.is_empty()) {
                explicit_table = false;
                rules(ExtractionEvent::Blank, &mut claims);
                continue;
            }
            let segment = u32::try_from(segments.len())?;
            segments.push(Segment {
                location: SourceLocation::SheetRow {
                    sheet: sheet.clone(),
                    row: start + u32::try_from(index + 1)?,
                },
                text: values.join(" | "),
            });
            if explicit_relations_header(&values) {
                explicit_table = true;
            } else if explicit_table && let Some(relation) = explicit_relation(&values, segment) {
                claims.push(relation);
            }
            rules(
                ExtractionEvent::SheetRow {
                    cells: &values,
                    segment,
                },
                &mut claims,
            );
        }
    }
    Ok((segments, claims))
}
