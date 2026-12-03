//! Borrowed parser events for supplemental extraction rules. Segment indexes
//! are zero-based offsets into the document's returned list of source segments.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub enum ExtractionEvent<'a> {
    TextDocument(&'a str),
    PdfDocument(&'a [String]),
    Blank,
    TextLine {
        text: &'a str,
        segment: u32,
        /// Includes the opening and closing Markdown fences.
        in_code_block: bool,
    },
    MarkdownRow {
        cells: &'a [&'a str],
        segment: u32,
        /// True for the header and rows of an explicit relation table.
        explicit_table: bool,
    },
    PdfLine {
        text: &'a str,
        segment: u32,
    },
    PdfPage {
        text: &'a str,
        segment: u32,
    },
    Sheet(&'a str),
    SheetRow {
        cells: &'a [&'a str],
        segment: u32,
    },
}
