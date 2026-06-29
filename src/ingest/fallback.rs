use std::path::Path;

use super::Extractor;

/// Fallback extractor that always "supports" any file.
/// Returns a string combining filename, parent directory, extension, and MIME type.
pub struct FallbackExtractor;

impl FallbackExtractor {
    pub fn new() -> Self {
        Self
    }
}

impl Default for FallbackExtractor {
    fn default() -> Self {
        Self::new()
    }
}

impl Extractor for FallbackExtractor {
    fn supports(&self, _mime: &str, _extension: &str) -> bool {
        // Always supports everything
        true
    }

    fn extract(&self, path: &Path) -> anyhow::Result<String> {
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unknown");

        let parent_dir = path
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("unknown");

        let extension = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("");

        let mime = infer_mime_fallback(path);

        let content = format!(
            "file: {}\ndirectory: {}\nextension: {}\nmime: {}",
            file_name, parent_dir, extension, mime
        );

        Ok(content)
    }
}

/// Infer MIME type from extension as a fallback.
fn infer_mime_fallback(path: &Path) -> String {
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    match extension.as_str() {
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
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;

    #[test]
    fn test_supports_always_true() {
        let extractor = FallbackExtractor::new();
        assert!(extractor.supports("anything", "any"));
        assert!(extractor.supports("", ""));
    }

    #[test]
    fn test_extract() {
        let extractor = FallbackExtractor::new();

        let mut file = NamedTempFile::new().unwrap();
        write!(file, "test content").unwrap();

        let path = file.path();
        let result = extractor.extract(path).unwrap();

        assert!(result.contains("file:"));
        assert!(result.contains("directory:"));
        assert!(result.contains("extension:"));
        assert!(result.contains("mime:"));
    }
}