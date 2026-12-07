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
        for turn in &request.history {
            messages.push(serde_json::json!({
                "role": "user",
                "content": turn.user,
            }));
            messages.push(serde_json::json!({
                "role": "assistant",
                "content": turn.assistant,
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

        let parsed = response
            .json::<ChatCompletion>()
            .await
            .map_err(|_| LlmError::NoCompletion)?;
        let content = parsed
            .choices
            .into_iter()
            .next()
            .and_then(|choice| choice.message.content)
            .ok_or(LlmError::NoCompletion)?;
        Ok(LlmResponse::new(content))
    }
}

#[cfg(test)]
mod tests {
    use crate::config::{Config, LLM_API_KEY, LLM_BASE_URL, LLM_RETRIES, LLM_TIMEOUT_MS};
    use crate::llm::{LlmRequest, LlmStack};
    use axum::extract::State;
    use axum::response::IntoResponse;
    use axum::routing::post;
    use axum::Router;
    use std::io::Write;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    const BAD_KEY: &str = r#"{"code":"invalid-argument","error":"Incorrect API key provided..."}"#;
    const MARKER: &str = "provider-secret-body";
    const OTHER_400: &str = r#"{"error":"malformed request"}"#;

    struct LogWriter(Arc<Mutex<Vec<u8>>>);

    impl Write for LogWriter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[derive(Clone)]
    struct Probe {
        hits: Arc<AtomicUsize>,
        status: u16,
        body: &'static str,
    }

    async fn reply(State(probe): State<Probe>) -> axum::response::Response {
        probe.hits.fetch_add(1, Ordering::SeqCst);
        let status = axum::http::StatusCode::from_u16(probe.status)
            .unwrap_or(axum::http::StatusCode::INTERNAL_SERVER_ERROR);
        (status, probe.body).into_response()
    }

    async fn serve(status: u16, body: &'static str) -> (String, Arc<AtomicUsize>) {
        let hits = Arc::new(AtomicUsize::new(0));
        let probe = Probe {
            hits: Arc::clone(&hits),
            status,
            body,
        };
        let app = Router::new()
            .route("/v1/chat/completions", post(reply))
            .with_state(probe);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (format!("http://{addr}/v1"), hits)
    }

    fn stack_for(base: &str) -> LlmStack {
        let config = Config::from_lookup(|name| match name {
            LLM_API_KEY => Some("test-key".to_owned()),
            LLM_BASE_URL => Some(base.to_owned()),
            LLM_RETRIES => Some("1".to_owned()),
            LLM_TIMEOUT_MS => Some("1000".to_owned()),
            _ => None,
        })
        .unwrap();
        LlmStack::from_config(&config).unwrap()
    }

    #[tokio::test(flavor = "current_thread")]
    async fn logs_omit_provider_bodies_and_the_api_key() {
        let buffer = Arc::new(Mutex::new(Vec::<u8>::new()));
        let sink = Arc::clone(&buffer);
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_ansi(false)
            .with_writer(move || LogWriter(Arc::clone(&sink)))
            .finish();
        let _guard = tracing::subscriber::set_default(subscriber);
        let request = LlmRequest::new("system", "user");

        let (base, _) = serve(400, BAD_KEY).await;
        let _ = stack_for(&base).llm().complete(request.clone()).await;

        let (base, _) = serve(400, OTHER_400).await;
        let _ = stack_for(&base).llm().complete(request.clone()).await;

        let (base, _) = serve(401, MARKER).await;
        let _ = stack_for(&base).llm().complete(request.clone()).await;

        let (base, _) = serve(429, MARKER).await;
        let _ = stack_for(&base).llm().complete(request.clone()).await;

        let (base, _) = serve(500, MARKER).await;
        let _ = stack_for(&base).llm().complete(request.clone()).await;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let _ = stack_for(&format!("http://127.0.0.1:{port}/v1"))
            .llm()
            .complete(request)
            .await;

        let text = String::from_utf8(buffer.lock().unwrap_or_else(|p| p.into_inner()).clone())
            .unwrap_or_default();
        assert!(
            text.contains("LLM request failed"),
            "client failures were not logged"
        );
        assert!(
            text.contains("could not be reached"),
            "connection failure was not logged"
        );
        for secret in [
            "test-key",
            "Incorrect API key",
            "invalid-argument",
            BAD_KEY,
            MARKER,
            "malformed request",
        ] {
            assert!(!text.contains(secret), "logs contain {secret}");
        }
    }

    fn roles_and_contents(body: &serde_json::Value) -> (Vec<String>, Vec<String>) {
        let messages = body["messages"].as_array().cloned().unwrap_or_default();
        let field = |name: &str| {
            messages
                .iter()
                .map(|message| message[name].as_str().unwrap_or_default().to_owned())
                .collect()
        };
        (field("role"), field("content"))
    }

    #[test]
    fn an_earlier_turn_is_sent_as_user_then_assistant_before_the_new_message() {
        let config = Config::from_lookup(|name| match name {
            LLM_API_KEY => Some("test-key".to_owned()),
            _ => None,
        })
        .unwrap();
        let client = super::OpenAiCompat::new(&config.llm).unwrap();

        let first = client.body(&LlmRequest::new("system", "propose"));
        assert_eq!(
            roles_and_contents(&first),
            (
                vec!["system".to_owned(), "user".to_owned()],
                vec!["system".to_owned(), "propose".to_owned()]
            )
        );

        let repair =
            client.body(&LlmRequest::new("system", "fix it").with_turn("propose", "{\"id\":9}"));
        assert_eq!(
            roles_and_contents(&repair),
            (
                vec![
                    "system".to_owned(),
                    "user".to_owned(),
                    "assistant".to_owned(),
                    "user".to_owned()
                ],
                vec![
                    "system".to_owned(),
                    "propose".to_owned(),
                    "{\"id\":9}".to_owned(),
                    "fix it".to_owned()
                ]
            )
        );
        assert_eq!(
            repair["response_format"],
            serde_json::json!({"type": "json_object"})
        );
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_2xx_reply_without_a_completion_is_not_a_refusal() {
        let request = LlmRequest::new("system", "user");
        for body in [
            MARKER,
            r#"{"choices":[]}"#,
            r#"{"choices":[{"message":{}}]}"#,
        ] {
            let (base, hits) = serve(200, body).await;
            let err = stack_for(&base)
                .llm()
                .complete(request.clone())
                .await
                .unwrap_err();
            assert_eq!(err, crate::llm::LlmError::NoCompletion, "{body}");
            assert!(!err.is_retryable(), "{body}");
            assert!(!err.is_transport(), "{body}");
            assert_eq!(hits.load(Ordering::SeqCst), 1, "{body}");
        }
    }
}
