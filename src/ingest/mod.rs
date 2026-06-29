use std::path::Path;

// Re-export extractors for convenience
pub mod fallback;
pub mod media;
pub mod office;
pub mod pdf;
pub mod text;

/// Extractor trait for content extraction from files.
///
/// Implementors must be thread-safe (Send + Sync) to allow
/// concurrent extraction across multiple files.
pub trait Extractor: Send + Sync {
    /// Check if this extractor supports the given MIME type and file extension.
    fn supports(&self, mime: &str, extension: &str) -> bool;

    /// Extract text content from the file at the given path.
    fn extract(&self, path: &Path) -> anyhow::Result<String>;
}

/// Pipeline that tries multiple extractors in priority order,
/// falling back to the final fallback extractor if needed.
pub struct IngestPipeline {
    extractors: Vec<Box<dyn Extractor>>,
    fallback: Box<dyn Extractor>,
}

impl IngestPipeline {
    /// Create a new pipeline with the given extractors and fallback.
    pub fn new(
        extractors: Vec<Box<dyn Extractor>>,
        fallback: Box<dyn Extractor>,
    ) -> Self {
        Self {
            extractors,
            fallback,
        }
    }

    /// Extract content from a file using the first supporting extractor.
    /// Returns the fallback content if no extractor produces output.
    pub fn extract(&self, path: &Path) -> String {
        // Guard: path must exist
        if !path.exists() {
            return String::new();
        }

        let extension = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();

        let mime = infer_mime_type(path);

        // Try each extractor in priority order
        for extractor in &self.extractors {
            if extractor.supports(&mime, &extension) {
                match extractor.extract(path) {
                    Ok(content) if !content.is_empty() => return content,
                    Ok(_) | Err(_) => continue,
                }
            }
        }

        // Fall back to the fallback extractor
        self.fallback.extract(path).unwrap_or_default()
    }
}

/// Detect MIME type from file extension and content.
fn infer_mime_type(path: &Path) -> String {
    // First try extension-based detection
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    let mime_from_ext = match extension.as_str() {
        "txt" => "text/plain",
        "md" | "markdown" => "text/markdown",
        "rs" => "text/x-rust",
        "py" => "text/x-python",
        "js" => "text/javascript",
        "ts" => "text/typescript",
        "go" => "text/x-go",
        "c" => "text/x-c",
        "cpp" | "cc" | "cxx" => "text/x-c++",
        "h" | "hpp" => "text/x-chdr",
        "toml" => "text/toml",
        "json" => "application/json",
        "yaml" | "yml" => "text/yaml",
        "xml" => "application/xml",
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "pdf" => "application/pdf",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        _ => "application/octet-stream",
    };

    mime_from_ext.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_infer_mime_type() {
        assert_eq!(infer_mime_type(Path::new("test.pdf")), "application/pdf");
        assert_eq!(infer_mime_type(Path::new("test.RS")), "text/x-rust");
        assert_eq!(infer_mime_type(Path::new("test.TXT")), "text/plain");
        assert_eq!(infer_mime_type(Path::new("test.unknown")), "application/octet-stream");
    }
}