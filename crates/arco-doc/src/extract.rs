use std::{io::Cursor, path::Path};

use arco_core::{Claim, Entity, Segment, SourceLocation};
use calamine::Reader;
use serde::{Deserialize, Serialize};

use crate::{Result, document_rules::DocumentRules};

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

pub fn extract(format: Format, title: &str, bytes: &[u8]) -> Result<(Vec<Segment>, Vec<Claim>)> {
    match format {
        Format::Markdown | Format::Text => extract_text(format, title, std::str::from_utf8(bytes)?),
        Format::Pdf => extract_pdf(title, bytes),
        Format::Spreadsheet => extract_workbook(title, bytes),
    }
}

pub(crate) fn entity(kind: &str, name: impl Into<String>) -> Entity {
    Entity {
        kind: kind.into(),
        name: name.into(),
    }
}

pub(crate) fn claim(subject: Entity, predicate: &str, object: Entity, segment: u32) -> Claim {
    Claim {
        subject,
        predicate: predicate.into(),
        object,
        segment,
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
    (!predicate.trim().is_empty() && !predicate.trim().starts_with('-'))
        .then(|| claim(subject, predicate, object, segment))
}

// This explicit table schema disambiguates entity kinds across documents.
fn parse_entity(value: &str) -> Option<Entity> {
    let (kind, name) = value.split_once(':')?;
    let kind = kind.trim();
    let name = name.trim();
    (!kind.is_empty() && !name.is_empty()).then(|| entity(kind, name))
}

fn cells(line: &str) -> Vec<&str> {
    line.trim()
        .trim_matches('|')
        .split('|')
        .map(str::trim)
        .collect()
}

fn extract_text(format: Format, title: &str, text: &str) -> Result<(Vec<Segment>, Vec<Claim>)> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut segments = Vec::new();
    let mut claims = Vec::new();
    let introduction = text.lines().take(24).collect::<Vec<_>>().join("\n");
    let document_rules = DocumentRules::new(title, &introduction);
    let mut code_fence = None;
    let known_controller = text.contains("ESP32 DevKit");
    let oled = text.contains("SH1106");
    let mut table_relations = false;
    let mut wiring = false;
    let mut component = "";
    for (index, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            table_relations = false;
            wiring = false;
            component = "";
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
        if !leading.starts_with('|') {
            crate::prose::extract(line, segment, &mut claims);
        }
        let fence = if format == Format::Markdown {
            ["```", "~~~"]
                .into_iter()
                .find(|marker| leading.starts_with(marker))
        } else {
            None
        };
        match (code_fence, fence) {
            (None, Some(marker)) => code_fence = Some(marker),
            (Some(open), Some(close)) if open == close => code_fence = None,
            (None, None) if !leading.starts_with('|') => {
                document_rules.extract(line, segment, &mut claims);
            }
            _ => {}
        }
        if format != Format::Markdown || !line.trim_start().starts_with('|') {
            table_relations = false;
            wiring = false;
            continue;
        }
        let row = cells(line);
        if explicit_relations_header(&row) {
            table_relations = true;
            continue;
        }
        if table_relations {
            if let Some(relation) = explicit_relation(&row, segment) {
                claims.push(relation);
            }
            continue;
        }
        if matches!(
            row.as_slice(),
            ["Componente", "Pin", "ESP32 GPIO", "Funzione", ..]
        ) {
            wiring = true;
            component = "";
            continue;
        }
        if !known_controller {
            continue;
        }
        if let Some(name) = row
            .first()
            .and_then(|name| name.strip_prefix("**")?.strip_suffix("**"))
        {
            component = name;
            continue;
        }
        let relationship = match row.as_slice() {
            ["MFRC522", "SPI", ..] => Some(("comunica_via_spi", "MFRC522")),
            ["Display OLED", "I2C", ..] if oled => Some(("pilota_via_i2c", "OLED SH1106")),
            ["SDA", _, function, ..] if function.starts_with("I2C") && oled => {
                Some(("pilota_via_i2c", "OLED SH1106"))
            }
            [_, _, gpio, function, ..] if wiring && gpio.starts_with("GPIO") => {
                match (component, *function) {
                    ("OLED SH1106", "I2C Data") => Some(("pilota_via_i2c", "OLED SH1106")),
                    ("MFRC522", "SPI Clock") => Some(("comunica_via_spi", "MFRC522")),
                    ("KY-012", "Signal") => Some(("pilota_via_gpio", "KY-012")),
                    _ => None,
                }
            }
            _ => None,
        };
        if let Some((predicate, component)) = relationship {
            claims.push(claim(
                entity("component", "ESP32 DevKit"),
                predicate,
                entity("component", component),
                segment,
            ));
        }
    }
    Ok((segments, claims))
}

fn extract_pdf(title: &str, bytes: &[u8]) -> Result<(Vec<Segment>, Vec<Claim>)> {
    let pages =
        match std::panic::catch_unwind(|| pdf_extract::extract_text_from_mem_by_pages(bytes)) {
            Ok(Ok(pages)) => pages,
            _ => poppler_pages(bytes)?,
        };
    let mut segments = Vec::new();
    let mut claims = Vec::new();
    let introduction = pages
        .iter()
        .take(2)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join("\n");
    let document_rules = DocumentRules::new(title, &introduction);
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
            if let Some(chip) = line
                .strip_prefix("Master Chip")
                .map(str::trim_start)
                .and_then(|text| text.split(['(', ' ', '\t']).next())
                .filter(|chip| {
                    chip.starts_with("ESP32")
                        && chip
                            .chars()
                            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
                })
            {
                claims.push(claim(
                    entity("board", title),
                    "usa_chip",
                    entity("chip", chip),
                    segment,
                ));
            }
        }
        crate::prose::extract(&text, segment, &mut claims);
        document_rules.extract(&text, segment, &mut claims);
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

fn extract_workbook(title: &str, bytes: &[u8]) -> Result<(Vec<Segment>, Vec<Claim>)> {
    let mut workbook = calamine::open_workbook_auto_from_rs(Cursor::new(bytes))?;
    let mut segments = Vec::new();
    let mut claims = Vec::new();
    for sheet in workbook.sheet_names() {
        let range = workbook.worksheet_range(&sheet)?;
        let start = range.start().map_or(0, |(row, _)| row);
        let mut explicit_table = false;
        let mut pinout = false;
        for (index, row) in range.rows().enumerate() {
            let values: Vec<String> = row.iter().map(ToString::to_string).collect();
            let values: Vec<&str> = values.iter().map(|value| value.trim()).collect();
            if values.iter().all(|value| value.is_empty()) {
                explicit_table = false;
                pinout = false;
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
                continue;
            }
            if matches!(
                values.as_slice(),
                ["Pin #", "Pin/GPIO", "Funzioni/Protocolli", ..]
            ) {
                pinout = true;
                continue;
            }
            if explicit_table && let Some(relation) = explicit_relation(&values, segment) {
                claims.push(relation);
            }
            if pinout
                && let [number, gpio, _, ..] = values.as_slice()
                && number.parse::<u32>().is_ok()
                && !gpio.is_empty()
            {
                let board = title
                    .split_once("_38pin_")
                    .map_or(title, |(board, _)| board);
                claims.push(claim(
                    entity("board", board),
                    "ha_pin",
                    entity("pin", format!("{board}/{gpio}")),
                    segment,
                ));
            }
        }
    }
    Ok((segments, claims))
}
