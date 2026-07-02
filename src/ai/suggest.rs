use std::path::Path;

use crate::ai::client::OllamaClient;
use crate::ai::config::{load_config, get_tags_for_prompt};
use crate::ai::prompt::build_tag_suggestion_prompt;
use crate::ai::response::TagSuggestionResponse;
use crate::db;
use crate::ingest::IngestPipeline;

/// Tag suggestion result with confidence scores.
#[derive(Debug, Clone)]
pub struct Suggestion {
    pub existing_tags: Vec<(String, f32)>,
    pub new_tags: Vec<NewTagSuggestion>,
    pub confidence: f32,
}

#[derive(Debug, Clone)]
pub struct NewTagSuggestion {
    pub name: String,
    pub description: String,
    pub confidence: f32,
}

/// Get AI-powered tag suggestions for a file.
///
/// Uses the ingest pipeline to extract content, builds a prompt with
/// existing tags, queries Ollama, and parses the response.
///
/// # Arguments
/// * `file_path` - Path to the file to analyze
/// * `pipeline` - The ingest pipeline for content extraction
///
/// # Returns
/// A Suggestion with existing tag recommendations, new tag proposals,
/// and an overall confidence score.
pub fn get_suggestions_for_file(
    file_path: &Path,
    pipeline: &IngestPipeline,
) -> anyhow::Result<Suggestion> {
    // Guard: file must exist
    if !file_path.exists() {
        anyhow::bail!("File does not exist: {}", file_path.display());
    }

    // Load Ollama configuration
    let config = load_config();
    let client = OllamaClient::new(config);

    // Connect to database for existing tags
    let conn = db::init_db()?;
    let existing_tags = get_tags_for_prompt(&conn)?;

    // Guard: if no tags exist, we can't suggest existing tags
    // but we can still suggest new ones
    let has_existing_tags = !existing_tags.is_empty();

    // Extract content from file
    let content_summary = pipeline.extract(file_path);

    // Determine file type
    let file_type = infer_file_type(file_path);

    // Build the prompt
    let prompt = build_tag_suggestion_prompt(
        file_path,
        &file_type,
        &content_summary,
        &existing_tags,
    );

    // Call Ollama (async in a sync context)
    let runtime = tokio::runtime::Runtime::new()?;
    let response_text = runtime.block_on(client.chat(&prompt))?;

    // Parse the response
    let parsed = TagSuggestionResponse::from_json(&response_text)?;

    // Validate that existing tags actually exist in our database
    let validated_existing_tags = if has_existing_tags {
        let tag_names: Vec<&str> = existing_tags.iter()
            .map(|(_, n, _)| n.as_str())
            .collect();

        parsed.existing_tags
            .into_iter()
            .filter(|tag| tag_names.contains(&tag.as_str()))
            .map(|tag| (tag, parsed.confidence))
            .collect()
    } else {
        Vec::new()
    };

    let new_tags = parsed.new_tags
        .into_iter()
        .map(|t| NewTagSuggestion {
            name: t.name,
            description: t.description,
            confidence: parsed.confidence,
        })
        .collect();

    Ok(Suggestion {
        existing_tags: validated_existing_tags,
        new_tags,
        confidence: parsed.confidence,
    })
}

/// Get suggestions for a directory of files.
pub fn get_suggestions_for_directory(dir_path: &Path) -> anyhow::Result<Vec<(std::path::PathBuf, Suggestion)>> {
    // Guard: directory must exist and be a directory
    if !dir_path.exists() {
        anyhow::bail!("Path does not exist: {}", dir_path.display());
    }
    if !dir_path.is_dir() {
        anyhow::bail!("Path is not a directory: {}", dir_path.display());
    }

    let pipeline = build_default_pipeline();
    let mut results = Vec::new();

    for entry in std::fs::read_dir(dir_path)? {
        let entry = entry?;
        let path = entry.path();

        if path.is_file() {
            match get_suggestions_for_file(&path, &pipeline) {
                Ok(suggestion) => {
                    if !suggestion.existing_tags.is_empty() || !suggestion.new_tags.is_empty() {
                        results.push((path, suggestion));
                    }
                }
                Err(e) => {
                    eprintln!("Warning: failed to analyze {:?}: {}", path, e);
                }
            }
        }
    }

    Ok(results)
}

/// Build the default ingest pipeline with all available extractors.
fn build_default_pipeline() -> IngestPipeline {
    use crate::ingest::{pdf, text, office, fallback, media};

    let extractors: Vec<Box<dyn crate::ingest::Extractor>> = vec![
        Box::new(pdf::PdfExtractor),
        Box::new(text::TextExtractor),
        Box::new(office::OfficeExtractor),
        Box::new(media::MediaExtractor),
    ];

    let fallback_extractor = Box::new(fallback::FallbackExtractor);

    IngestPipeline::new(extractors, fallback_extractor)
}

/// Infer a human-readable file type from the path.
fn infer_file_type(path: &Path) -> String {
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    match extension.as_str() {
        "pdf" => "PDF".to_string(),
        "doc" | "docx" => "Word Document".to_string(),
        "xls" | "xlsx" => "Spreadsheet".to_string(),
        "ppt" | "pptx" => "Presentation".to_string(),
        "txt" | "text" => "Text File".to_string(),
        "md" | "markdown" => "Markdown".to_string(),
        "rs" => "Rust Source".to_string(),
        "py" => "Python Source".to_string(),
        "js" => "JavaScript".to_string(),
        "ts" => "TypeScript".to_string(),
        "json" => "JSON".to_string(),
        "toml" => "TOML".to_string(),
        "yaml" | "yml" => "YAML".to_string(),
        "png" | "jpg" | "jpeg" | "gif" | "webp" => "Image".to_string(),
        "mp3" | "wav" | "flac" => "Audio".to_string(),
        "mp4" | "mkv" | "avi" => "Video".to_string(),
        "zip" | "tar" | "gz" | "rar" => "Archive".to_string(),
        _ => {
            if extension.is_empty() {
                "Unknown".to_string()
            } else {
                format!("{} file", extension.to_uppercase())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ============================================================
    // INFER_FILE_TYPE TESTS - Documents
    // ============================================================

    #[test]
    fn test_infer_file_type_pdf() {
        assert_eq!(infer_file_type(Path::new("test.pdf")), "PDF");
        assert_eq!(infer_file_type(Path::new("document.PDF")), "PDF");
    }

    #[test]
    fn test_infer_file_type_word() {
        assert_eq!(infer_file_type(Path::new("document.doc")), "Word Document");
        assert_eq!(infer_file_type(Path::new("document.docx")), "Word Document");
        assert_eq!(infer_file_type(Path::new("DOC.DOCX")), "Word Document");
    }

    #[test]
    fn test_infer_file_type_spreadsheet() {
        assert_eq!(infer_file_type(Path::new("data.xls")), "Spreadsheet");
        assert_eq!(infer_file_type(Path::new("data.xlsx")), "Spreadsheet");
        assert_eq!(infer_file_type(Path::new("SPREADSHEET.XLSX")), "Spreadsheet");
    }

    #[test]
    fn test_infer_file_type_presentation() {
        assert_eq!(infer_file_type(Path::new("slides.ppt")), "Presentation");
        assert_eq!(infer_file_type(Path::new("slides.pptx")), "Presentation");
    }

    // ============================================================
    // INFER_FILE_TYPE TESTS - Text/Markdown
    // ============================================================

    #[test]
    fn test_infer_file_type_text() {
        assert_eq!(infer_file_type(Path::new("readme.txt")), "Text File");
        assert_eq!(infer_file_type(Path::new("notes.TXT")), "Text File");
    }

    #[test]
    fn test_infer_file_type_markdown() {
        assert_eq!(infer_file_type(Path::new("readme.md")), "Markdown");
        assert_eq!(infer_file_type(Path::new("notes.markdown")), "Markdown");
    }

    // ============================================================
    // INFER_FILE_TYPE TESTS - Code Files
    // ============================================================

    #[test]
    fn test_infer_file_type_rust() {
        assert_eq!(infer_file_type(Path::new("main.rs")), "Rust Source");
        assert_eq!(infer_file_type(Path::new("lib.RS")), "Rust Source");
        assert_eq!(infer_file_type(Path::new("RUST.RS")), "Rust Source");
    }

    #[test]
    fn test_infer_file_type_python() {
        assert_eq!(infer_file_type(Path::new("script.py")), "Python Source");
        assert_eq!(infer_file_type(Path::new("SCRIPT.PY")), "Python Source");
    }

    #[test]
    fn test_infer_file_type_javascript() {
        assert_eq!(infer_file_type(Path::new("app.js")), "JavaScript");
        assert_eq!(infer_file_type(Path::new("APP.JS")), "JavaScript");
    }

    #[test]
    fn test_infer_file_type_typescript() {
        assert_eq!(infer_file_type(Path::new("types.ts")), "TypeScript");
        assert_eq!(infer_file_type(Path::new("TYPES.TS")), "TypeScript");
    }

    #[test]
    fn test_infer_file_type_json() {
        assert_eq!(infer_file_type(Path::new("config.json")), "JSON");
        assert_eq!(infer_file_type(Path::new("CONFIG.JSON")), "JSON");
    }

    #[test]
    fn test_infer_file_type_toml() {
        assert_eq!(infer_file_type(Path::new("Cargo.toml")), "TOML");
        assert_eq!(infer_file_type(Path::new("CONFIG.TOML")), "TOML");
    }

    #[test]
    fn test_infer_file_type_yaml() {
        assert_eq!(infer_file_type(Path::new("config.yaml")), "YAML");
        assert_eq!(infer_file_type(Path::new("config.yml")), "YAML");
    }

    // ============================================================
    // INFER_FILE_TYPE TESTS - Media
    // ============================================================

    #[test]
    fn test_infer_file_type_image() {
        assert_eq!(infer_file_type(Path::new("photo.png")), "Image");
        assert_eq!(infer_file_type(Path::new("photo.jpg")), "Image");
        assert_eq!(infer_file_type(Path::new("photo.jpeg")), "Image");
        assert_eq!(infer_file_type(Path::new("animation.gif")), "Image");
        assert_eq!(infer_file_type(Path::new("PHOTO.PNG")), "Image");
    }

    #[test]
    fn test_infer_file_type_audio() {
        assert_eq!(infer_file_type(Path::new("song.mp3")), "Audio");
        assert_eq!(infer_file_type(Path::new("track.wav")), "Audio");
        assert_eq!(infer_file_type(Path::new("music.flac")), "Audio");
        assert_eq!(infer_file_type(Path::new("AUDIO.MP3")), "Audio");
    }

    #[test]
    fn test_infer_file_type_video() {
        assert_eq!(infer_file_type(Path::new("movie.mp4")), "Video");
        assert_eq!(infer_file_type(Path::new("clip.mkv")), "Video");
        assert_eq!(infer_file_type(Path::new("video.avi")), "Video");
        assert_eq!(infer_file_type(Path::new("VIDEO.MP4")), "Video");
    }

    // ============================================================
    // INFER_FILE_TYPE TESTS - Archives
    // ============================================================

    #[test]
    fn test_infer_file_type_zip() {
        assert_eq!(infer_file_type(Path::new("archive.zip")), "Archive");
        assert_eq!(infer_file_type(Path::new("backup.ZIP")), "Archive");
    }

    #[test]
    fn test_infer_file_type_tar() {
        assert_eq!(infer_file_type(Path::new("backup.tar")), "Archive");
        assert_eq!(infer_file_type(Path::new("backup.tar.gz")), "Archive");
    }

    #[test]
    fn test_infer_file_type_rar() {
        assert_eq!(infer_file_type(Path::new("archive.rar")), "Archive");
    }

    // ============================================================
    // INFER_FILE_TYPE TESTS - Unknown/Edge Cases
    // ============================================================

    #[test]
    fn test_infer_file_type_no_extension() {
        assert_eq!(infer_file_type(Path::new("noextension")), "Unknown");
        assert_eq!(infer_file_type(Path::new("README")), "Unknown");
        assert_eq!(infer_file_type(Path::new(".hidden")), "Unknown");
    }

    #[test]
    fn test_infer_file_type_unknown_extension() {
        assert_eq!(infer_file_type(Path::new("file.xyz")), "XYZ file");
        assert_eq!(infer_file_type(Path::new("file.abc")), "ABC file");
        assert_eq!(infer_file_type(Path::new("document.xyz")), "XYZ file");
    }
}