//! AI/Ollama integration for corten.
//!
//! This module provides AI-powered tag suggestions by connecting to a local
//! or remote Ollama instance. It uses the ingest pipeline to extract content
//! from files, builds prompts with existing tag context, and parses the model's
//! JSON responses.
//!
//! # Configuration
//!
//! Configuration is loaded from `~/.config/corten/config.toml`:
//!
//! ```toml
//! [ollama]
//! base_url = "http://ollama.akinus21.com"
//! model = "llama3.2"
//! ```
//!
//! # Example
//!
//! ```ignore
//! use corten::ai::suggest;
//! use corten::ingest::IngestPipeline;
//!
//! let pipeline = suggest::build_default_pipeline();
//! let result = suggest::get_suggestions_for_file(path, &pipeline);
//! ```

pub mod client;
pub mod config;
pub mod prompt;
pub mod response;
pub mod suggest;

pub use client::OllamaClient;
pub use config::OllamaConfig;
pub use suggest::{get_suggestions_for_directory, get_suggestions_for_file, Suggestion};