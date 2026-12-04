#![forbid(unsafe_code)]
//! Optional rules preserved from the original corpus pilot. The adapter only
//! produces claims, leaving parsing, permissions and persistence to the caller.
mod document_rules;
mod knowledge_prose;
mod prose;

use arco_core::{Claim, Entity};
use arco_proto::ExtractionEvent;
use document_rules::DocumentRules;

fn entity(kind: &str, name: impl Into<String>) -> Entity {
    Entity {
        kind: kind.into(),
        name: name.into(),
    }
}

fn claim(subject: Entity, predicate: &str, object: Entity, segment: u32) -> Claim {
    Claim {
        subject,
        predicate: predicate.into(),
        object,
        segment,
    }
}

/// One session per original document. Parser events arrive in source order.
pub struct CompatibilityRules<'a> {
    title: &'a str,
    document: Option<DocumentRules<'a>>,
    controller: bool,
    oled: bool,
    wiring: bool,
    component: String,
    pinout: bool,
}

impl<'a> CompatibilityRules<'a> {
    pub fn new(title: &'a str) -> Self {
        Self {
            title,
            document: None,
            controller: false,
            oled: false,
            wiring: false,
            component: String::new(),
            pinout: false,
        }
    }

    pub fn observe(&mut self, event: ExtractionEvent<'_>, claims: &mut Vec<Claim>) {
        use ExtractionEvent::*;
        match event {
            TextDocument(text) => {
                let intro = text.lines().take(24).collect::<Vec<_>>().join("\n");
                self.document = Some(DocumentRules::new(self.title, &intro));
                self.controller = text.contains("ESP32 DevKit");
                self.oled = text.contains("SH1106");
            }
            PdfDocument(pages) => {
                let intro = pages
                    .iter()
                    .take(2)
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join("\n");
                self.document = Some(DocumentRules::new(self.title, &intro));
            }
            Blank => {
                self.component.clear();
                self.wiring = false;
                self.pinout = false;
            }
            TextLine {
                text,
                segment,
                in_code_block,
            } => {
                self.wiring = false;
                if !text.trim_start().starts_with('|') {
                    prose::extract(text, segment, claims);
                    if !in_code_block && let Some(claim) = knowledge_prose::extract(text, segment) {
                        claims.push(claim);
                    }
                    if !in_code_block && let Some(rules) = &self.document {
                        rules.extract(text, segment, claims);
                    }
                }
            }
            MarkdownRow {
                cells,
                segment,
                explicit_table: false,
            } => self.markdown_row(cells, segment, claims),
            PdfLine { text, segment } => {
                if let Some(chip) = text
                    .strip_prefix("Master Chip")
                    .map(str::trim_start)
                    .and_then(|text| text.split(['(', ' ', '\t']).next())
                    .filter(|chip| {
                        chip.starts_with("ESP32")
                            && chip.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                    })
                {
                    claims.push(claim(
                        entity("board", self.title),
                        "usa_chip",
                        entity("chip", chip),
                        segment,
                    ));
                }
            }
            PdfPage { text, segment } => {
                prose::extract(text, segment, claims);
                if let Some(rules) = &self.document {
                    rules.extract(text, segment, claims);
                }
            }
            Sheet(_) => self.pinout = false,
            SheetRow { cells, segment } => self.sheet_row(cells, segment, claims),
            _ => {}
        }
    }

    fn markdown_row(&mut self, row: &[&str], segment: u32, claims: &mut Vec<Claim>) {
        if matches!(row, ["Componente", "Pin", "ESP32 GPIO", "Funzione", ..]) {
            self.wiring = true;
            self.component.clear();
            return;
        }
        if !self.controller {
            return;
        }
        if let Some(name) = row
            .first()
            .and_then(|name| name.strip_prefix("**")?.strip_suffix("**"))
        {
            self.component.clear();
            self.component.push_str(name);
            return;
        }
        let edge = match row {
            ["MFRC522", "SPI", ..] => Some(("comunica_via_spi", "MFRC522")),
            ["Display OLED", "I2C", ..] if self.oled => Some(("pilota_via_i2c", "OLED SH1106")),
            ["SDA", _, function, ..] if function.starts_with("I2C") && self.oled => {
                Some(("pilota_via_i2c", "OLED SH1106"))
            }
            [_, _, gpio, function, ..] if self.wiring && gpio.starts_with("GPIO") => {
                match (self.component.as_str(), *function) {
                    ("OLED SH1106", "I2C Data") => Some(("pilota_via_i2c", "OLED SH1106")),
                    ("MFRC522", "SPI Clock") => Some(("comunica_via_spi", "MFRC522")),
                    ("KY-012", "Signal") => Some(("pilota_via_gpio", "KY-012")),
                    _ => None,
                }
            }
            _ => None,
        };
        if let Some((predicate, name)) = edge {
            claims.push(claim(
                entity("component", "ESP32 DevKit"),
                predicate,
                entity("component", name),
                segment,
            ));
        }
    }

    fn sheet_row(&mut self, cells: &[&str], segment: u32, claims: &mut Vec<Claim>) {
        if matches!(cells, ["Pin #", "Pin/GPIO", "Funzioni/Protocolli", ..]) {
            self.pinout = true;
        } else if self.pinout
            && let [number, gpio, _, ..] = cells
            && number.parse::<u32>().is_ok()
            && !gpio.is_empty()
        {
            let board = self
                .title
                .split_once("_38pin_")
                .map_or(self.title, |(board, _)| board);
            claims.push(claim(
                entity("board", board),
                "ha_pin",
                entity("pin", format!("{board}/{gpio}")),
                segment,
            ));
        }
    }
}
