//! MCP tool definitions and implementations.
//!
//! Each tool wraps existing corten DB/AI functions and returns
//! JSON-RPC compatible responses.

use crate::db;
use crate::models::Tag;
use crate::ai::suggest::{self};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Result type for tool responses.
type ToolResult<T> = Result<T, String>;

/// Tag a file with one or more tags.
/// Expects `file_path` and `tags` (comma-separated string).
pub fn tag_file(file_path: &str, tags_input: &str) -> ToolResult<String> {
    let conn = db::init_db().map_err(|e| format!("DB error: {}", e))?;

    let canonical_path = std::fs::canonicalize(file_path)
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| {
            format!("Warning: Could not resolve absolute path for '{}', using as-is. File may not be accessible via FUSE mount.", file_path);
            file_path.to_string()
        });

    let tag_names: Vec<String> = tags_input
        .split(',')
        .map(|s| s.trim().to_lowercase())
        .collect();

    let mut tagged = Vec::new();
    let mut not_found = Vec::new();

    for tag_name in &tag_names {
        if tag_name.is_empty() {
            continue;
        }

        let all_tags = db::get_all_tags(&conn).map_err(|e| format!("DB error: {}", e))?;

        if let Some((id, _, _)) = all_tags.iter().find(|(_, n, _)| n == tag_name) {
            db::tag_file(&conn, &canonical_path, *id).map_err(|e| format!("Tag error: {}", e))?;
            tagged.push(tag_name.clone());
        } else {
            not_found.push(tag_name.clone());
        }
    }

    if !not_found.is_empty() {
        return Err(format!("Tags not found: {}. Create them first with corten_add_tag.", not_found.join(", ")));
    }

    Ok(format!("Tagged '{}' with: {}", canonical_path, tagged.join(", ")))
}

/// Find files matching a boolean tag query.
/// Supports AND, OR, NOT operators.
pub fn query_files(query: &str) -> ToolResult<Vec<String>> {
    let conn = db::init_db().map_err(|e| format!("DB error: {}", e))?;

    db::query_files(&conn, query).map_err(|e| format!("Query error: {}", e))
}

/// List all tags with their descriptions.
pub fn list_tags() -> ToolResult<Vec<Tag>> {
    let conn = db::init_db().map_err(|e| format!("DB error: {}", e))?;

    let tags = db::get_all_tags(&conn).map_err(|e| format!("DB error: {}", e))?;

    Ok(tags
        .into_iter()
        .map(|(id, name, description)| Tag {
            id,
            name,
            description,
        })
        .collect())
}

/// Create a new tag with a description.
pub fn add_tag(name: &str, description: &str) -> ToolResult<Tag> {
    let name_lower = name.to_lowercase();

    if name_lower.is_empty() {
        return Err("Tag name cannot be empty.".to_string());
    }

    if description.is_empty() {
        return Err("Tag description cannot be empty.".to_string());
    }

    let conn = db::init_db().map_err(|e| format!("DB error: {}", e))?;

    let id = db::create_tag(&conn, &name_lower, description)
        .map_err(|e| format!("Create error: {}", e))?;

    Ok(Tag {
        id,
        name: name_lower,
        description: description.to_string(),
    })
}

/// Get tags for a specific file.
pub fn get_tags(file_path: &str) -> ToolResult<Vec<Tag>> {
    let conn = db::init_db().map_err(|e| format!("DB error: {}", e))?;

    let tags = db::get_tags_for_file(&conn, file_path)
        .map_err(|e| format!("DB error: {}", e))?;

    Ok(tags
        .into_iter()
        .map(|(id, name, description)| Tag {
            id,
            name,
            description,
        })
        .collect())
}

/// AI-powered tag suggestions for a file.
#[derive(Debug, Serialize, Deserialize)]
pub struct SuggestionResult {
    pub existing_tags: Vec<(String, f32)>,
    pub new_tags: Vec<NewTag>,
    pub confidence: f32,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct NewTag {
    pub name: String,
    pub description: String,
    pub confidence: f32,
}

pub fn suggest(file_path: &str) -> ToolResult<SuggestionResult> {
    let path = Path::new(file_path);

    if !path.exists() {
        return Err(format!("File does not exist: {}", file_path));
    }

    let pipeline = build_pipeline();

    let suggestion = suggest::get_suggestions_for_file(path, &pipeline)
        .map_err(|e| format!("AI error: {}", e))?;

    let existing_tags: Vec<(String, f32)> = suggestion
        .existing_tags
        .into_iter()
        .map(|(name, conf)| (name, conf))
        .collect();

    let new_tags: Vec<NewTag> = suggestion
        .new_tags
        .into_iter()
        .map(|t| NewTag {
            name: t.name,
            description: t.description,
            confidence: t.confidence,
        })
        .collect();

    Ok(SuggestionResult {
        existing_tags,
        new_tags,
        confidence: suggestion.confidence,
    })
}

/// Build the ingest pipeline with all available extractors.
fn build_pipeline() -> crate::ingest::IngestPipeline {
    use crate::ingest::{pdf, text, office, fallback, media};

    let extractors: Vec<Box<dyn crate::ingest::Extractor>> = vec![
        Box::new(pdf::PdfExtractor),
        Box::new(text::TextExtractor),
        Box::new(office::OfficeExtractor),
        Box::new(media::MediaExtractor),
    ];

    let fallback_extractor = Box::new(fallback::FallbackExtractor);

    crate::ingest::IngestPipeline::new(extractors, fallback_extractor)
}