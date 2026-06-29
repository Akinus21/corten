use std::io::Read;
use std::path::Path;

use super::Extractor;

/// Extractor for DOCX and XLSX files (ZIP archives containing XML).
pub struct OfficeExtractor;

impl OfficeExtractor {
    pub fn new() -> Self {
        Self
    }
}

impl Default for OfficeExtractor {
    fn default() -> Self {
        Self::new()
    }
}

impl Extractor for OfficeExtractor {
    fn supports(&self, mime: &str, extension: &str) -> bool {
        matches!(
            (mime, extension),
            (
                "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
                "docx"
            )
                | (
                    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                    "xlsx"
                )
                | ("application/vnd.openxmlformats-officedocument.presentationml.presentation", "pptx")
        )
    }

    fn extract(&self, path: &Path) -> anyhow::Result<String> {
        let file = fs_err::File::open(path)?;
        let mut archive = zip::ZipArchive::new(file)?;

        let mut text_content = Vec::new();

        // DOCX contains document.xml, XLSX contains sharedStrings.xml and sheet*.xml
        for i in 0..archive.len() {
            let mut zip_entry = archive.by_index(i)?;

            // Skip non-XML entries
            let name = zip_entry.name().to_lowercase();
            if !name.ends_with(".xml") {
                continue;
            }

            // For DOCX: read document.xml (main content)
            // For XLSX: read sharedStrings.xml (shared strings) and sheet*.xml
            let is_docx_content = name == "word/document.xml";
            let is_xlsx_strings = name == "xl/sharedstrings.xml";
            let is_xlsx_sheet = name.starts_with("xl/worksheets/sheet") && name.ends_with(".xml");

            if is_docx_content || is_xlsx_strings || is_xlsx_sheet {
                let mut xml_content = String::new();
                zip_entry.read_to_string(&mut xml_content)?;
                let extracted = extract_text_from_xml(&xml_content);
                if !extracted.is_empty() {
                    text_content.push(extracted);
                }
            }
        }

        let content = text_content.join("\n");
        Ok(content)
    }
}

/// Extract plain text from XML content, stripping tags.
fn extract_text_from_xml(xml: &str) -> String {
    let mut result = Vec::new();
    let mut in_tag = false;
    let mut in_entity = false;
    let mut entity_buffer = String::new();

    let bytes = xml.as_bytes();

    for i in 0..bytes.len() {
        let c = bytes[i] as char;

        if in_entity {
            entity_buffer.push(c);
            if c == ';' {
                // Resolve common entities
                let entity = &entity_buffer[..entity_buffer.len() - 1];
                let resolved = match entity {
                    "amp" => "&",
                    "lt" => "<",
                    "gt" => ">",
                    "quot" => "\"",
                    "apos" => "'",
                    "nbsp" => " ",
                    _ => &entity_buffer,
                };
                result.extend(resolved.chars());
                entity_buffer.clear();
                in_entity = false;
            }
        } else if c == '&' {
            in_entity = true;
            entity_buffer.clear();
        } else if c == '<' {
            in_tag = true;
        } else if c == '>' {
            in_tag = false;
        } else if !in_tag {
            result.push(c);
        }
    }

    // Normalize whitespace
    let text = result.into_iter().collect::<String>();
    let mut normalized = Vec::new();
    let mut last_was_whitespace = false;

    for c in text.chars() {
        if c.is_whitespace() {
            if !last_was_whitespace {
                normalized.push(' ');
                last_was_whitespace = true;
            }
        } else {
            normalized.push(c);
            last_was_whitespace = false;
        }
    }

    normalized.into_iter().collect::<String>().trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_supports() {
        let extractor = OfficeExtractor::new();

        assert!(extractor.supports(
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            "docx"
        ));
        assert!(extractor.supports(
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            "xlsx"
        ));
        assert!(!extractor.supports("application/pdf", "pdf"));
        assert!(!extractor.supports("text/plain", "txt"));
    }

    #[test]
    fn test_extract_text_from_xml() {
        let xml = "<w:p><w:r><w:t>Hello</w:t></w:r><w:r><w:t> World</w:t></w:r></w:p>";
        let text = extract_text_from_xml(xml);
        assert_eq!(text, "Hello World");
    }
}