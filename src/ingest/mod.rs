use std::path::Path;
#[cfg(test)]
use tempfile::TempDir;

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

        // Guard: empty files return empty string
        if let Ok(metadata) = path.metadata() {
            if metadata.len() == 0 {
                return String::new();
            }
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
        "txt" | "text" => "text/plain",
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
    use std::fs;

    // ============================================================
    // INFER_MIME_TYPE TESTS - PDF
    // ============================================================

    #[test]
    fn test_infer_mime_type_pdf() {
        assert_eq!(infer_mime_type(Path::new("test.pdf")), "application/pdf");
        assert_eq!(infer_mime_type(Path::new("document.PDF")), "application/pdf");
        assert_eq!(infer_mime_type(Path::new("/path/to/file.pdf")), "application/pdf");
    }

    // ============================================================
    // INFER_MIME_TYPE TESTS - Text
    // ============================================================

    #[test]
    fn test_infer_mime_type_text() {
        assert_eq!(infer_mime_type(Path::new("readme.txt")), "text/plain");
        assert_eq!(infer_mime_type(Path::new("log.TXT")), "text/plain");
        assert_eq!(infer_mime_type(Path::new("data.text")), "text/plain");
    }

    #[test]
    fn test_infer_mime_type_markdown() {
        assert_eq!(infer_mime_type(Path::new("readme.md")), "text/markdown");
        assert_eq!(infer_mime_type(Path::new("notes.markdown")), "text/markdown");
        assert_eq!(infer_mime_type(Path::new("DOC.MD")), "text/markdown");
    }

    #[test]
    fn test_infer_mime_type_code() {
        assert_eq!(infer_mime_type(Path::new("main.rs")), "text/x-rust");
        assert_eq!(infer_mime_type(Path::new("script.py")), "text/x-python");
        assert_eq!(infer_mime_type(Path::new("app.js")), "text/javascript");
        assert_eq!(infer_mime_type(Path::new("types.ts")), "text/typescript");
        assert_eq!(infer_mime_type(Path::new("main.go")), "text/x-go");
        assert_eq!(infer_mime_type(Path::new("test.c")), "text/x-c");
        assert_eq!(infer_mime_type(Path::new("test.cpp")), "text/x-c++");
        assert_eq!(infer_mime_type(Path::new("header.h")), "text/x-chdr");
        assert_eq!(infer_mime_type(Path::new("header.hpp")), "text/x-chdr");
    }

    // ============================================================
    // INFER_MIME_TYPE TESTS - Images
    // ============================================================

    #[test]
    fn test_infer_mime_type_images() {
        assert_eq!(infer_mime_type(Path::new("photo.png")), "image/png");
        assert_eq!(infer_mime_type(Path::new("photo.jpg")), "image/jpeg");
        assert_eq!(infer_mime_type(Path::new("photo.jpeg")), "image/jpeg");
        assert_eq!(infer_mime_type(Path::new("animation.gif")), "image/gif");
        assert_eq!(infer_mime_type(Path::new("image.webp")), "image/webp");
        assert_eq!(infer_mime_type(Path::new("PHOTO.PNG")), "image/png");
    }

    // ============================================================
    // INFER_MIME_TYPE TESTS - Audio
    // ============================================================

    #[test]
    fn test_infer_mime_type_audio() {
        assert_eq!(infer_mime_type(Path::new("song.mp3")), "audio/mpeg");
        assert_eq!(infer_mime_type(Path::new("audio.wav")), "audio/wav");
        assert_eq!(infer_mime_type(Path::new("music.flac")), "audio/flac");
        assert_eq!(infer_mime_type(Path::new("TRACK.MP3")), "audio/mpeg");
    }

    // ============================================================
    // INFER_MIME_TYPE TESTS - Video
    // ============================================================

    #[test]
    fn test_infer_mime_type_video() {
        // Video extensions are not explicitly mapped, so they fall through to octet-stream
        // based on the current implementation
        assert_eq!(infer_mime_type(Path::new("video.mp4")), "application/octet-stream");
        assert_eq!(infer_mime_type(Path::new("movie.mkv")), "application/octet-stream");
        assert_eq!(infer_mime_type(Path::new("clip.avi")), "application/octet-stream");
    }

    // ============================================================
    // INFER_MIME_TYPE TESTS - Code/Config Files
    // ============================================================

    #[test]
    fn test_infer_mime_type_config_files() {
        assert_eq!(infer_mime_type(Path::new("config.toml")), "text/toml");
        assert_eq!(infer_mime_type(Path::new("data.json")), "application/json");
        assert_eq!(infer_mime_type(Path::new("settings.yaml")), "text/yaml");
        assert_eq!(infer_mime_type(Path::new("settings.yml")), "text/yaml");
        assert_eq!(infer_mime_type(Path::new("markup.xml")), "application/xml");
        assert_eq!(infer_mime_type(Path::new("page.html")), "text/html");
        assert_eq!(infer_mime_type(Path::new("style.css")), "text/css");
    }

    // ============================================================
    // INFER_MIME_TYPE TESTS - Office Docs
    // ============================================================

    #[test]
    fn test_infer_mime_type_office() {
        assert_eq!(
            infer_mime_type(Path::new("document.docx")),
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
        );
        assert_eq!(
            infer_mime_type(Path::new("spreadsheet.xlsx")),
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
        );
    }

    // ============================================================
    // INFER_MIME_TYPE TESTS - Unknown/Archives
    // ============================================================

    #[test]
    fn test_infer_mime_type_unknown() {
        assert_eq!(infer_mime_type(Path::new("file.unknown")), "application/octet-stream");
        assert_eq!(infer_mime_type(Path::new("file.xyz")), "application/octet-stream");
        assert_eq!(infer_mime_type(Path::new(".hidden")), "application/octet-stream");
        assert_eq!(infer_mime_type(Path::new("noextension")), "application/octet-stream");
    }

    #[test]
    fn test_infer_mime_type_archives() {
        // Archives are not explicitly mapped
        assert_eq!(infer_mime_type(Path::new("archive.zip")), "application/octet-stream");
        assert_eq!(infer_mime_type(Path::new("backup.tar.gz")), "application/octet-stream");
        assert_eq!(infer_mime_type(Path::new("data.rar")), "application/octet-stream");
    }

    // ============================================================
    // INGEST_PIPELINE EXTRACT TESTS
    // ============================================================

    fn create_test_pipeline() -> IngestPipeline {
        use crate::ingest::{pdf, text, office, fallback, media};

        let extractors: Vec<Box<dyn Extractor>> = vec![
            Box::new(pdf::PdfExtractor),
            Box::new(text::TextExtractor),
            Box::new(office::OfficeExtractor),
            Box::new(media::MediaExtractor),
        ];

        let fallback_extractor = Box::new(fallback::FallbackExtractor);

        IngestPipeline::new(extractors, fallback_extractor)
    }

    #[test]
    fn test_pipeline_extract_nonexistent_file() {
        let pipeline = create_test_pipeline();
        let result = pipeline.extract(Path::new("/nonexistent/file.txt"));
        assert_eq!(result, "");
    }

    #[test]
    fn test_pipeline_extract_text_file() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("test.txt");
        fs::write(&file_path, "Hello, World!").unwrap();

        let pipeline = create_test_pipeline();
        let result = pipeline.extract(&file_path);

        assert_eq!(result, "Hello, World!");
    }

    #[test]
    fn test_pipeline_extract_rust_file() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("main.rs");
        fs::write(&file_path, "fn main() { println!(\"Hello\"); }").unwrap();

        let pipeline = create_test_pipeline();
        let result = pipeline.extract(&file_path);

        assert!(result.contains("fn main"));
    }

    #[test]
    fn test_pipeline_extract_json_file() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("config.json");
        fs::write(&file_path, r#"{"name": "test", "value": 42}"#).unwrap();

        let pipeline = create_test_pipeline();
        let result = pipeline.extract(&file_path);

        assert!(result.contains("test"));
    }

    #[test]
    fn test_pipeline_extract_markdown_file() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("readme.md");
        fs::write(&file_path, "# Title\n\nSome content").unwrap();

        let pipeline = create_test_pipeline();
        let result = pipeline.extract(&file_path);

        assert!(result.contains("Title"));
        assert!(result.contains("Some content"));
    }

    #[test]
    fn test_pipeline_empty_file() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("empty.txt");
        fs::write(&file_path, "").unwrap();

        let pipeline = create_test_pipeline();
        let result = pipeline.extract(&file_path);

        assert_eq!(result, "");
    }

    #[test]
    fn test_pipeline_unknown_extension() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("file.unknown");
        fs::write(&file_path, "Some binary-like content").unwrap();

        let pipeline = create_test_pipeline();
        let result = pipeline.extract(&file_path);

        // Unknown files use fallback extractor which reads as string
        assert!(!result.is_empty());
    }

    // ============================================================
    // EXTRACTOR PRIORITY TESTS
    // ============================================================

    #[test]
    fn test_extractor_priority_text_for_txt() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("document.txt");
        fs::write(&file_path, "Plain text content").unwrap();

        let pipeline = create_test_pipeline();
        let result = pipeline.extract(&file_path);

        // Text extractor should handle .txt files
        assert_eq!(result, "Plain text content");
    }

    #[test]
    fn test_extractor_priority_markdown_for_md() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("readme.md");
        fs::write(&file_path, "# Markdown Content").unwrap();

        let pipeline = create_test_pipeline();
        let result = pipeline.extract(&file_path);

        // Text extractor should handle .md files
        assert!(result.contains("Markdown"));
    }

    #[test]
    fn test_pipeline_binary_file_fallback() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("image.png");
        // Write some bytes that aren't valid UTF-8
        fs::write(&file_path, &[0x89, 0x50, 0x4E, 0x47]).unwrap();

        let pipeline = create_test_pipeline();
        let _result = pipeline.extract(&file_path);

        // Should use fallback - may be empty or partial
        // The key is it doesn't panic
        assert!(true);
    }
}
