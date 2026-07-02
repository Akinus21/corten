use reqwest::Client;
use std::time::Duration;

use super::config::OllamaConfig;
use super::response::OllamaResponse;

/// HTTP client for interacting with the Ollama API.
pub struct OllamaClient {
    client: Client,
    config: OllamaConfig,
}

impl OllamaClient {
    /// Create a new Ollama client with the given configuration.
    pub fn new(config: OllamaConfig) -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(60))
            .build()
            .expect("Failed to create HTTP client");

        Self { client, config }
    }

    /// Send a chat completion request to Ollama.
    ///
    /// # Arguments
    /// * `prompt` - The full prompt to send to the model
    ///
    /// # Returns
    /// The model's response text, or an error if the request failed.
    pub async fn chat(&self, prompt: &str) -> anyhow::Result<String> {
        let url = format!("{}/api/generate", self.config.base_url);

        let request_body = ChatRequest {
            model: self.config.model.clone(),
            prompt: prompt.to_string(),
            stream: false,
        };

        let response = self.client
            .post(&url)
            .json(&request_body)
            .send()
            .await
            .map_err(|e| anyhow::anyhow!("HTTP request failed: {}", e))?;

        // Guard: fail fast on non-success status codes
        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            anyhow::bail!("Ollama API error ({}): {}", status, body);
        }

        let ollama_resp: OllamaResponse = response
            .json()
            .await
            .map_err(|e| anyhow::anyhow!("Failed to parse Ollama response: {}", e))?;

        Ok(ollama_resp.response)
    }

    /// Get the base URL configured for this client.
    #[cfg(test)]
    pub fn base_url(&self) -> &str {
        &self.config.base_url
    }

    /// Get the model name configured for this client.
    #[cfg(test)]
    pub fn model(&self) -> &str {
        &self.config.model
    }
}

/// Request body structure for Ollama's `/api/generate` endpoint.
#[derive(serde::Serialize)]
struct ChatRequest {
    model: String,
    prompt: String,
    stream: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_client_creation() {
        let config = OllamaConfig::default();
        let client = OllamaClient::new(config);
        assert_eq!(client.base_url(), "http://ollama.akinus21.com");
        assert_eq!(client.model(), "minimax-m2.7:cloud");
    }
}