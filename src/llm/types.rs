use async_trait::async_trait;

use super::error::LlmError;

/// One completion request. The client turns this into a chat-completions call.
#[derive(Debug, Clone, PartialEq)]
pub struct LlmRequest {
    pub system: String,
    /// Earlier exchanges, oldest first. Each is sent as a user message and the
    /// model's assistant reply, before `user`.
    pub history: Vec<Turn>,
    pub user: String,
    /// Sent only when JSON mode is `json_schema`. Parsing does not require it.
    pub json_schema: Option<serde_json::Value>,
}

/// One earlier exchange: what was asked, and what the model replied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    pub user: String,
    pub assistant: String,
}

impl LlmRequest {
    pub fn new(system: impl Into<String>, user: impl Into<String>) -> Self {
        Self {
            system: system.into(),
            history: Vec::new(),
            user: user.into(),
            json_schema: None,
        }
    }

    /// Adds an earlier exchange after any already in `history`.
    pub fn with_turn(mut self, user: impl Into<String>, assistant: impl Into<String>) -> Self {
        self.history.push(Turn {
            user: user.into(),
            assistant: assistant.into(),
        });
        self
    }
}

/// The assistant text, before tolerant parsing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LlmResponse {
    pub content: String,
}

impl LlmResponse {
    pub fn new(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
        }
    }
}

/// Object-safe completion API. Decorators are generic over the inner `L`;
/// `AppState` can hold `Arc<dyn Llm>`.
#[async_trait]
pub trait Llm: Send + Sync {
    async fn complete(&self, request: LlmRequest) -> Result<LlmResponse, LlmError>;
}
