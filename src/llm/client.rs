use std::time::Duration;

use async_trait::async_trait;
use serde::Deserialize;

use crate::config::{JsonMode, LlmConfig};

use super::error::LlmError;
use super::types::{Llm, LlmRequest, LlmResponse};

/// OpenAI-compatible chat completions client. The response body of an error
/// is read and dropped so it is never logged or returned.
pub struct OpenAiCompat {
    http: reqwest::Client,
    base_url: String,
    model: String,
    temperature: f32,
    json_mode: JsonMode,
    api_key: crate::config::ApiKey,
}

impl OpenAiCompat {
    /// Returns an error when the key is missing, instead of panicking.
    pub fn new(config: &LlmConfig) -> Result<Self, LlmError> {
        let api_key = config.api_key.clone().ok_or(LlmError::NotConfigured)?;
        // The decorator is the attempt deadline. This is a backstop for a call
        // that is not wrapped, and so the connect phase cannot outlive one attempt.
        let http = reqwest::Client::builder()
            .connect_timeout(config.timeout)
            .timeout(config.timeout.saturating_add(Duration::from_secs(1)))
            .build()
            .map_err(|_| LlmError::Unreachable)?;
        Ok(Self {
            http,
            base_url: config.base_url.clone(),
            model: config.model.clone(),
            temperature: config.temperature,
            json_mode: config.json_mode,
            api_key,
        })
    }

    fn endpoint(&self) -> String {
        format!("{}/chat/completions", self.base_url)
    }

    fn body(&self, request: &LlmRequest) -> serde_json::Value {
        let mut messages = Vec::new();
        if !request.system.is_empty() {
            messages.push(serde_json::json!({
                "role": "system",
                "content": request.system,
            }));
        }
        messages.push(serde_json::json!({
            "role": "user",
            "content": request.user,
        }));
        let mut body = serde_json::json!({
            "model": self.model,
            "temperature": self.temperature,
            "messages": messages,
        });
        if let Some(format) = response_format(self.json_mode, request.json_schema.as_ref()) {
            body["response_format"] = format;
        }
        body
    }
}

fn response_format(
    mode: JsonMode,
    schema: Option<&serde_json::Value>,
) -> Option<serde_json::Value> {
    match mode {
        JsonMode::None => None,
        JsonMode::JsonObject => Some(serde_json::json!({"type": "json_object"})),
        JsonMode::JsonSchema => {
            let schema = schema.cloned().unwrap_or_else(generic_object_schema);
            Some(serde_json::json!({
                "type": "json_schema",
                "json_schema": {
                    "name": "skillpath_response",
                    "strict": false,
                    "schema": schema,
                }
            }))
        }
    }
}

fn generic_object_schema() -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "additionalProperties": true
    })
}

#[derive(Deserialize)]
struct ChatCompletion {
    choices: Vec<Choice>,
}

#[derive(Deserialize)]
struct Choice {
    message: AssistantMessage,
}

#[derive(Deserialize)]
struct AssistantMessage {
    content: Option<String>,
}

fn status_error(status: u16) -> LlmError {
    match status {
        401 | 403 => LlmError::KeyRejected,
        429 => LlmError::Unavailable { status },
        500..=599 => LlmError::Unavailable { status },
        _ => LlmError::BadStatus { status },
    }
}

async fn discard_body(response: reqwest::Response) {
    let _ = response.bytes().await;
}

/// True when the provider body mentions an API key. The bytes are not kept.
async fn body_names_api_key(response: reqwest::Response) -> bool {
    let Ok(bytes) = response.bytes().await else {
        return false;
    };
    let text = String::from_utf8_lossy(&bytes);
    text.to_ascii_lowercase().contains("api key")
}

#[async_trait]
impl Llm for OpenAiCompat {
    async fn complete(&self, request: LlmRequest) -> Result<LlmResponse, LlmError> {
        let pending = self
            .http
            .post(self.endpoint())
            .bearer_auth(self.api_key.expose())
            .json(&self.body(&request))
            .send()
            .await;
        let response = match pending {
            Ok(response) => response,
            Err(err) if err.is_timeout() => {
                tracing::warn!("LLM request timed out");
                return Err(LlmError::Timeout);
            }
            Err(_) => {
                tracing::warn!("LLM provider could not be reached");
                return Err(LlmError::Unreachable);
            }
        };

        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            tracing::warn!(status, "LLM request failed");
            // xAI reports a wrong key as 400. Only a missing header is 401.
            // The body is inspected and dropped; it is never logged or stored.
            if status == 400 {
                let rejected = body_names_api_key(response).await;
                return Err(if rejected {
                    LlmError::KeyRejected
                } else {
                    LlmError::BadStatus { status }
                });
            }
            discard_body(response).await;
            return Err(status_error(status));
        }

        let parsed = match response.json::<ChatCompletion>().await {
            Ok(parsed) => parsed,
            Err(_) => return Err(LlmError::BadStatus { status }),
        };
        let content = parsed
            .choices
            .into_iter()
            .next()
            .and_then(|choice| choice.message.content)
            .ok_or(LlmError::BadStatus { status })?;
        Ok(LlmResponse::new(content))
    }
}
