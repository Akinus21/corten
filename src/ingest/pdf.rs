use std::path::Path;

use super::Extractor;

/// Extractor for PDF files using lopdf.
pub struct PdfExtractor;

impl PdfExtractor {
    pub fn new() -> Self {
        Self
    }
}

impl Default for PdfExtractor {
    fn default() -> Self {
        Self::new()
    }
}

impl Extractor for PdfExtractor {
    fn supports(&self, mime: &str, extension: &str) -> bool {
        mime == "application/pdf" || extension == "pdf"
    }

    fn extract(&self, path: &Path) -> anyhow::Result<String> {
        let doc = lopdf::Document::load(path)?;

        let mut text_content = Vec::new();

        // Get list of page numbers
        let pages: Vec<u32> = doc.get_pages().keys().cloned().collect();

        // Iterate through all pages and extract text
        if !pages.is_empty() {
            if let Ok(all_text) = doc.extract_text(&pages) {
                text_content.push(all_text);
            }
        }

        let content = text_content.join("\n");
        Ok(content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_supports() {
        let extractor = PdfExtractor::new();

        assert!(extractor.supports("application/pdf", "pdf"));
        assert!(!extractor.supports("text/plain", "txt"));
        assert!(!extractor.supports("image/png", "png"));
    }
}