use serde::{Deserialize, Deserializer};

/// Response from the Ollama chat completion API.
#[derive(Debug, Clone, Deserialize)]
#[allow(dead_code)]
pub struct OllamaResponse {
    pub model: String,
    pub created_at: String,
    pub response: String,
    pub done: bool,
}

/// Parsed tag suggestion response in the format:
/// {
///   "existing_tags": ["tag1", "tag2"],
///   "new_tags": [{"name": "newtag", "description": "description"}],
///   "confidence": 0.92
/// }
#[derive(Debug, Clone)]
pub struct TagSuggestionResponse {
    pub existing_tags: Vec<String>,
    pub new_tags: Vec<NewTag>,
    pub confidence: f32,
}

#[derive(Debug, Clone)]
pub struct NewTag {
    pub name: String,
    pub description: String,
}

impl<'de> Deserialize<'de> for TagSuggestionResponse {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct RawNewTag {
            name: String,
            description: String,
        }

        #[derive(Deserialize)]
        struct RawSuggestionResponse {
            existing_tags: Vec<String>,
            new_tags: Vec<RawNewTag>,
            confidence: Option<f32>,
        }

        let raw = RawSuggestionResponse::deserialize(deserializer)?;

        Ok(Self {
            existing_tags: raw.existing_tags,
            new_tags: raw.new_tags.into_iter().map(|t| NewTag {
                name: t.name,
                description: t.description,
            }).collect(),
            confidence: raw.confidence.unwrap_or(0.5),
        })
    }
}

impl TagSuggestionResponse {
    /// Parse a JSON string into a TagSuggestionResponse.
    pub fn from_json(json_str: &str) -> anyhow::Result<Self> {
        let trimmed = json_str.trim();

        // Guard: fail fast on empty input
        if trimmed.is_empty() {
            anyhow::bail!("Empty response from Ollama");
        }

        // Try to extract JSON from potential markdown code blocks
        let json_content = extract_json_content(trimmed);

        serde_json::from_str(&json_content)
            .map_err(|e| anyhow::anyhow!("Failed to parse suggestion response: {} (input: {})", e, json_content))
    }
}

/// Extract JSON content from a string, handling markdown code blocks.
fn extract_json_content(content: &str) -> String {
    // Check for markdown code block format
    if content.contains("```json") {
        if let Some(start) = content.find("```json") {
            let after_start = &content[start + 7..];
            if let Some(end) = after_start.find("```") {
                return after_start[..end].trim().to_string();
            }
        }
    } else if content.contains("```") {
        if let Some(start) = content.find("```") {
            let after_start = &content[start + 3..];
            if let Some(end) = after_start.find("```") {
                return after_start[..end].trim().to_string();
            }
        }
    }

    content.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_basic_response() {
        let json = r#"{
            "existing_tags": ["work", "reference"],
            "new_tags": [
                {"name": "playbook", "description": "Documented procedures"}
            ],
            "confidence": 0.92
        }"#;

        let result = TagSuggestionResponse::from_json(json).unwrap();
        assert_eq!(result.existing_tags, vec!["work", "reference"]);
        assert_eq!(result.new_tags.len(), 1);
        assert_eq!(result.new_tags[0].name, "playbook");
        assert_eq!(result.confidence, 0.92);
    }

    #[test]
    fn test_parse_markdown_code_block() {
        let json = r#"```json
{
    "existing_tags": ["work"],
    "new_tags": [],
    "confidence": 0.85
}
```"#;

        let result = TagSuggestionResponse::from_json(json).unwrap();
        assert_eq!(result.existing_tags, vec!["work"]);
        assert_eq!(result.confidence, 0.85);
    }

    #[test]
    fn test_parse_empty_response() {
        assert!(TagSuggestionResponse::from_json("").is_err());
        assert!(TagSuggestionResponse::from_json("   ").is_err());
    }

    #[test]
    fn test_extract_json_content() {
        let with_markdown = "Here is the response:\n```json\n{\"test\": true}\n```";
        let extracted = extract_json_content(with_markdown);
        assert!(extracted.starts_with('{'));
        assert!(extracted.contains("\"test\": true"));
    }
}