use std::path::Path;
use std::fs;

use super::Extractor;

/// Extractor for plain text, markdown, and code files.
pub struct TextExtractor;

impl TextExtractor {
    pub fn new() -> Self {
        Self
    }
}

impl Default for TextExtractor {
    fn default() -> Self {
        Self::new()
    }
}

impl Extractor for TextExtractor {
    fn supports(&self, mime: &str, extension: &str) -> bool {
        // Text MIME types
        if mime.starts_with("text/") {
            return true;
        }

        // Code and config file extensions
        matches!(
            extension,
            "rs"
                | "py"
                | "js"
                | "ts"
                | "jsx"
                | "tsx"
                | "go"
                | "c"
                | "cpp"
                | "cc"
                | "cxx"
                | "h"
                | "hpp"
                | "cs"
                | "java"
                | "kt"
                | "swift"
                | "toml"
                | "json"
                | "yaml"
                | "yml"
                | "xml"
                | "html"
                | "htm"
                | "css"
                | "scss"
                | "sass"
                | "less"
                | "md"
                | "markdown"
                | "txt"
                | "log"
                | "sh"
                | "bash"
                | "zsh"
                | "fish"
                | "ps1"
                | "bat"
                | "cmd"
                | "sql"
                | "r"
                | "lua"
                | "rb"
                | "php"
                | "pl"
                | "pm"
                | "vim"
                | "vimrc"
                | "ini"
                | "cfg"
                | "conf"
                | "env"
                | "gitignore"
                | "dockerfile"
                | "makefile"
                | "cmake"
                | "gradle"
                | "sbt"
        )
    }

    fn extract(&self, path: &Path) -> anyhow::Result<String> {
        let content = fs::read_to_string(path)?;
        Ok(content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_supports() {
        let extractor = TextExtractor::new();

        // Text MIME types
        assert!(extractor.supports("text/plain", "txt"));
        assert!(extractor.supports("text/markdown", "md"));
        assert!(extractor.supports("text/html", "html"));

        // Code files
        assert!(extractor.supports("text/x-rust", "rs"));
        assert!(extractor.supports("text/x-python", "py"));
        assert!(extractor.supports("text/x-go", "go"));

        // Unsupported
        assert!(!extractor.supports("application/pdf", "pdf"));
        assert!(!extractor.supports("image/png", "png"));
    }
}