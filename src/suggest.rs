use crate::ai::suggest::{get_suggestions_for_directory, get_suggestions_for_file, Suggestion};
use crate::db;
use crate::ingest::IngestPipeline;
use std::path::Path;

/// AI-powered tag suggestions for a file or directory.
///
/// This module provides two modes:
/// 1. AI mode (default): Uses Ollama to analyze files and suggest tags
/// 2. Fallback mode: Uses keyword-based analysis if AI is unavailable

/// Maximum number of suggestions to display
const MAX_SUGGESTIONS: usize = 5;

/// Suggest tags for a single file using AI.
pub fn suggest_tags_for_path(target: &str) {
    let conn = match db::init_db() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Error opening database: {}", e);
            return;
        }
    };

    let existing_tags = match db::get_all_tags(&conn) {
        Ok(tags) => tags,
        Err(e) => {
            eprintln!("Error fetching tags: {}", e);
            return;
        }
    };

    if existing_tags.is_empty() {
        println!("No tags exist yet. Create some tags first with: corten new-tag <name> <description>");
        return;
    }

    let path = Path::new(target);
    if !path.exists() {
        eprintln!("File not found: {}", target);
        return;
    }

    // Build the ingest pipeline
    let pipeline = build_ingest_pipeline();

    // Get AI suggestions
    match get_suggestions_for_file(path, &pipeline) {
        Ok(suggestion) => {
            print_suggestions(path, &suggestion);
        }
        Err(e) => {
            eprintln!("AI suggestion failed: {}. Falling back to keyword analysis.", e);
            // Fallback to keyword-based analysis
            let target_name = path.file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
                .unwrap_or_else(|| target.to_lowercase());

            let fallback_suggestions = analyze_and_suggest(&target_name, &existing_tags);
            print_fallback_suggestions(target, fallback_suggestions);
        }
    }
}

/// Suggest tags for all files in a directory using AI.
pub fn suggest_for_directory(dir_path: &str) {
    let path = Path::new(dir_path);
    if !path.is_dir() {
        eprintln!("'{}' is not a directory.", dir_path);
        return;
    }

    println!("Scanning directory with AI: {}", dir_path);

    let conn = match db::init_db() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Error opening database: {}", e);
            return;
        }
    };

    let existing_tags = match db::get_all_tags(&conn) {
        Ok(tags) => tags,
        Err(e) => {
            eprintln!("Error fetching tags: {}", e);
            return;
        }
    };

    if existing_tags.is_empty() {
        println!("No tags exist yet. Create some tags first with: corten new-tag <name> <description>");
        return;
    }

    // Get AI suggestions for directory
    match get_suggestions_for_directory(path) {
        Ok(results) => {
            let count = results.len();
            if results.is_empty() {
                println!("No suggestions for any files in directory.");
            } else {
                for (file_path, suggestion) in results {
                    let file_name = file_path.file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| file_path.to_string_lossy().to_string());

                    println!("\n{}:", file_name);
                    print_suggestions(&file_path, &suggestion);
                }
                println!("\nScanned {} file(s) with AI suggestions.", count);
            }
        }
        Err(e) => {
            eprintln!("AI directory scan failed: {}. Falling back to keyword analysis.", e);
            // Fallback to keyword-based analysis
            let entries = match std::fs::read_dir(path) {
                Ok(e) => e,
                Err(e) => {
                    eprintln!("Error reading directory: {}", e);
                    return;
                }
            };

            let mut file_count = 0;
            for entry in entries.flatten() {
                let file_path = entry.path();
                if file_path.is_file() {
                    file_count += 1;
                    let file_name = file_path.file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();

                    let target_name = file_name.to_lowercase();
                    let suggestions = analyze_and_suggest(&target_name, &existing_tags);

                    if !suggestions.is_empty() {
                        println!("\n{}:", file_name);
                        print_fallback_suggestions(&file_name, suggestions);
                    }
                }
            }

            if file_count == 0 {
                println!("No files found in directory.");
            } else {
                println!("\nScanned {} file(s) with fallback keyword analysis.", file_count);
            }
        }
    }
}

/// Print AI suggestions in a formatted way.
fn print_suggestions(file_path: &Path, suggestion: &Suggestion) {
    let _file_name = file_path.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| file_path.to_string_lossy().to_string());

    if suggestion.existing_tags.is_empty() && suggestion.new_tags.is_empty() {
        println!("  No tag suggestions (confidence: {:.0}%)", suggestion.confidence * 100.0);
        return;
    }

    println!("  Confidence: {:.0}%", suggestion.confidence * 100.0);

    if !suggestion.existing_tags.is_empty() {
        println!("  Existing tags:");
        for (tag_name, confidence) in suggestion.existing_tags.iter().take(MAX_SUGGESTIONS) {
            println!("    {} ({:.0}% confidence)", tag_name, confidence * 100.0);
        }
    }

    if !suggestion.new_tags.is_empty() {
        println!("  New tags (will be created):");
        for new_tag in suggestion.new_tags.iter().take(MAX_SUGGESTIONS) {
            println!("    {} - {}", new_tag.name, new_tag.description);
        }
    }
}

/// Print fallback keyword-based suggestions.
fn print_fallback_suggestions(target: &str, suggestions: Vec<(String, f32)>) {
    if suggestions.is_empty() {
        let conn = match db::init_db() {
            Ok(c) => c,
            Err(_) => return,
        };

        let existing_tags = match db::get_all_tags(&conn) {
            Ok(tags) => tags,
            Err(_) => return,
        };

        println!("No suggestions for '{}'. Existing tags: {}",
            target,
            existing_tags.iter().map(|(_, n, _)| n.as_str()).collect::<Vec<_>>().join(", ")
        );
    } else {
        println!("Suggested tags for '{}' (keyword analysis):", target);
        for (tag_name, confidence) in &suggestions {
            println!("  {} ({:.0}% confidence)", tag_name, confidence * 100.0);
        }
    }
}

/// Build the ingest pipeline with all available extractors.
fn build_ingest_pipeline() -> IngestPipeline {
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

/// Fallback keyword-based analysis when AI is unavailable.
fn analyze_and_suggest(target_name: &str, tags: &[(i64, String, String)]) -> Vec<(String, f32)> {
    let mut suggestions = Vec::new();
    let target_lower = target_name.to_lowercase();

    let keywords: &[(&str, &[&str])] = &[
        ("school", &["school", "learn", "education", "course", "book", "tutorial", "study"]),
        ("work", &["work", "office", "project", "client", "meeting", "report", "presentation"]),
        ("personal", &["personal", "private", " diary", "note", "journal"]),
        ("photo", &["photo", "image", "picture", "camera", "gallery", "photo"]),
        ("video", &["video", "movie", "clip", "film", "watch"]),
        ("music", &["music", "song", "audio", "mp3", "playlist"]),
        ("document", &["doc", "pdf", "txt", "note", "letter"]),
        ("code", &["code", "src", "git", "repository", "programming", "script"]),
        ("download", &["download", "downloads"]),
        ("archive", &["zip", "tar", "gz", "rar", "archive", "compressed"]),
    ];

    for (_, tag_name, description) in tags {
        let tag_lower = tag_name.to_lowercase();
        let desc_lower = description.to_lowercase();

        let mut confidence: f32 = 0.0;

        for (keyword, related) in keywords {
            if tag_lower.contains(keyword) || desc_lower.contains(keyword) {
                confidence += 0.3;
            }
            for rel in *related {
                if target_lower.contains(rel) {
                    confidence += 0.2;
                }
            }
        }

        if target_lower.contains(&tag_lower) {
            confidence += 0.5;
        }

        if confidence > 0.1 {
            suggestions.push((tag_name.clone(), confidence.min(1.0)));
        }
    }

    suggestions.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    suggestions.truncate(MAX_SUGGESTIONS);
    suggestions
}