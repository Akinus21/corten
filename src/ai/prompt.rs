use std::path::Path;

/// Build a prompt for the Ollama model to suggest tags for a file.
///
/// The prompt includes:
/// - Instructions for the AI role and rules
/// - List of existing tags with descriptions
/// - File metadata (path, type, content summary)
///
/// # Arguments
/// * `file_path` - Path to the file being analyzed
/// * `file_type` - MIME type or extension of the file
/// * `content_summary` - A brief summary of the file's content
/// * `existing_tags` - List of (id, name, description) tuples for existing tags
///
/// # Returns
/// A formatted prompt string ready to send to the Ollama API.
pub fn build_tag_suggestion_prompt(
    file_path: &Path,
    file_type: &str,
    content_summary: &str,
    existing_tags: &[(i64, String, String)],
) -> String {
    let file_path_str = file_path.to_string_lossy();
    let file_name = file_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| file_path_str.to_string());

    let mut prompt = String::new();

    prompt.push_str("You are a file tagging assistant. Given a file's content summary and a list of ");
    prompt.push_str("existing tags with their descriptions, suggest which tags apply to this file.\n");
    prompt.push_str("You may also suggest new tags if none of the existing ones fit.\n\n");

    prompt.push_str("IMPORTANT RULES:\n");
    prompt.push_str("- For existing tags: return only tags that genuinely apply based on the description\n");
    prompt.push_str("- For new tags: you MUST provide a description explaining what this tag means\n");
    prompt.push_str("- Return JSON only, no prose\n\n");

    // Add existing tags section
    prompt.push_str("Existing tags:\n");
    if existing_tags.is_empty() {
        prompt.push_str("- (no tags defined yet)\n");
    } else {
        for (_, name, description) in existing_tags {
            prompt.push_str("- \"");
            prompt.push_str(name);
            prompt.push_str("\": ");
            prompt.push_str(description);
            prompt.push('\n');
        }
    }
    prompt.push('\n');

    // Add file metadata
    prompt.push_str("File path: ");
    prompt.push_str(&file_path_str);
    prompt.push('\n');

    prompt.push_str("File name: ");
    prompt.push_str(&file_name);
    prompt.push('\n');

    prompt.push_str("File type: ");
    prompt.push_str(file_type);
    prompt.push('\n');

    prompt.push_str("Content summary: ");
    prompt.push_str(content_summary);
    prompt.push_str("\n\n");

    // Add response format
    prompt.push_str("Respond with JSON in this exact format:\n");
    prompt.push_str(r#"{
  "existing_tags": ["tag1", "tag2"],
  "new_tags": [
    {
      "name": "newtag",
      "description": "Description of what this tag means"
    }
  ],
  "confidence": 0.92
}"#);
    prompt.push('\n');

    prompt
}

/// Format existing tags as a list of (name, description) pairs for inspection.
#[cfg(test)]
pub fn format_tags_for_display(tags: &[(i64, String, String)]) -> String {
    if tags.is_empty() {
        return "No tags defined".to_string();
    }

    let formatted: Vec<String> = tags
        .iter()
        .map(|(_, name, desc)| format!("\"{}\" ({})", name, desc))
        .collect();

    formatted.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn test_build_prompt_with_tags() {
        let path = PathBuf::from("/home/user/Documents/report.pdf");
        let tags = vec![
            (1, "work".to_string(), "Work-related files".to_string()),
            (2, "reference".to_string(), "Files for future reference".to_string()),
        ];

        let prompt = build_tag_suggestion_prompt(
            &path,
            "application/pdf",
            "A quarterly financial report",
            &tags,
        );

        assert!(prompt.contains("work"));
        assert!(prompt.contains("reference"));
        assert!(prompt.contains("report.pdf"));
        assert!(prompt.contains("application/pdf"));
        assert!(prompt.contains("quarterly financial report"));
        assert!(prompt.contains("existing_tags"));
        assert!(prompt.contains("new_tags"));
    }

    #[test]
    fn test_build_prompt_empty_tags() {
        let path = PathBuf::from("/tmp/test.txt");
        let tags: Vec<(i64, String, String)> = vec![];

        let prompt = build_tag_suggestion_prompt(
            &path,
            "text/plain",
            "Some content",
            &tags,
        );

        assert!(prompt.contains("(no tags defined yet)"));
    }

    #[test]
    fn test_format_tags_for_display() {
        let tags = vec![
            (1, "work".to_string(), "Work files".to_string()),
            (2, "personal".to_string(), "Personal files".to_string()),
        ];

        let formatted = format_tags_for_display(&tags);
        assert!(formatted.contains("work"));
        assert!(formatted.contains("Work files"));
        assert!(formatted.contains("personal"));
    }
}