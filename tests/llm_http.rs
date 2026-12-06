mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::post;
use axum::{Json, Router};
use learning_path_service::config::{
    LLM_BASE_URL, LLM_JSON_MODE, LLM_MODEL, LLM_RETRIES, LLM_TEMPERATURE, LLM_TIMEOUT_MS,
};
use learning_path_service::llm::{
    run_task, AdviceOrigin, LlmError, LlmRequest, LlmStack, ProposalValidator, RepairIssue, Task,
};
use serde::Deserialize;
use serde_json::Value;

const MARKER: &str = "provider-secret-body";

#[derive(Clone)]
struct Fake {
    hits: Arc<AtomicUsize>,
    bodies: Arc<Mutex<Vec<Value>>>,
    auths: Arc<Mutex<Vec<String>>>,
    status: StatusCode,
    content: Option<String>,
    /// Error body. `None` uses the shared marker. Not used when `content` is set.
    error_body: Option<String>,
}

async fn chat(
    State(fake): State<Fake>,
    headers: HeaderMap,
    body: Bytes,
) -> axum::response::Response {
    fake.hits.fetch_add(1, Ordering::SeqCst);
    if let Ok(value) = serde_json::from_slice::<Value>(&body) {
        lock(&fake.bodies).push(value);
    }
    if let Some(auth) = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
    {
        lock(&fake.auths).push(auth.to_owned());
    }
    if let Some(content) = &fake.content {
        let payload = serde_json::json!({
            "id": "fake",
            "choices": [{
                "index": 0,
                "message": {"role": "assistant", "content": content},
                "finish_reason": "stop"
            }]
        });
        return Json(payload).into_response();
    }
    let body = fake.error_body.clone().unwrap_or_else(|| MARKER.to_owned());
    (fake.status, body).into_response()
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

async fn spawn(fake: Fake) -> String {
    let app = Router::new()
        .route("/v1/chat/completions", post(chat))
        .with_state(fake);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{addr}/v1")
}

fn error_fake(status: StatusCode) -> Fake {
    Fake {
        hits: Arc::new(AtomicUsize::new(0)),
        bodies: Arc::new(Mutex::new(Vec::new())),
        auths: Arc::new(Mutex::new(Vec::new())),
        status,
        content: None,
        error_body: None,
    }
}

fn rendered(err: &LlmError) -> String {
    format!("{err} {err:?}")
}

const XAI_BAD_KEY: &str = r#"{"code":"invalid-argument","error":"Incorrect API key provided..."}"#;

#[tokio::test]
async fn http_400_invalid_api_key_is_rejected() {
    let mut fake = error_fake(StatusCode::BAD_REQUEST);
    fake.error_body = Some(XAI_BAD_KEY.to_owned());
    let hits = Arc::clone(&fake.hits);
    let base = spawn(fake).await;
    let stack = LlmStack::from_config(&common::stack_config(&[(LLM_BASE_URL, &base)])).unwrap();
    let request = LlmRequest::new("system", "user");

    let err = stack.llm().complete(request.clone()).await.unwrap_err();
    assert_eq!(err, LlmError::KeyRejected);
    let shown = rendered(&err);
    assert!(!shown.contains("Incorrect API key"));
    assert!(!shown.contains("invalid-argument"));
    assert!(!shown.contains(XAI_BAD_KEY));
    assert!(!shown.contains("test-key"));
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    assert!(stack.key_rejected());

    let again = stack.llm().complete(request).await.unwrap_err();
    assert_eq!(again, LlmError::KeyRejected);
    assert_eq!(hits.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn http_400_without_an_api_key_mention_is_not_a_rejected_key() {
    let mut fake = error_fake(StatusCode::BAD_REQUEST);
    fake.error_body = Some(r#"{"code":"invalid-argument","error":"malformed request"}"#.to_owned());
    let hits = Arc::clone(&fake.hits);
    let base = spawn(fake).await;
    let stack = LlmStack::from_config(&common::stack_config(&[(LLM_BASE_URL, &base)])).unwrap();
    let request = LlmRequest::new("system", "user");

    let err = stack.llm().complete(request.clone()).await.unwrap_err();
    assert_eq!(err, LlmError::BadStatus { status: 400 });
    assert!(!stack.key_rejected());
    assert_eq!(hits.load(Ordering::SeqCst), 1);

    let again = stack.llm().complete(request).await.unwrap_err();
    assert_eq!(again, LlmError::BadStatus { status: 400 });
    assert_eq!(hits.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn http_rejected_key_does_not_retry_or_reveal_the_body() {
    for status in [StatusCode::UNAUTHORIZED, StatusCode::FORBIDDEN] {
        let fake = error_fake(status);
        let hits = Arc::clone(&fake.hits);
        let base = spawn(fake).await;
        let stack = LlmStack::from_config(&common::stack_config(&[(LLM_BASE_URL, &base)])).unwrap();
        let request = LlmRequest::new("system", "user");

        let err = stack.llm().complete(request.clone()).await.unwrap_err();
        assert_eq!(err, LlmError::KeyRejected, "{status}");
        assert!(!rendered(&err).contains(MARKER), "{status}");
        assert_eq!(hits.load(Ordering::SeqCst), 1, "{status}");
        assert!(stack.key_rejected(), "{status}");

        let again = stack.llm().complete(request.clone()).await.unwrap_err();
        assert_eq!(again, LlmError::KeyRejected, "{status}");
        assert_eq!(hits.load(Ordering::SeqCst), 1, "{status}");

        stack.set_chaos(learning_path_service::config::ChaosMode::Ok);
        let third = stack.llm().complete(request).await.unwrap_err();
        assert_eq!(third, LlmError::KeyRejected, "{status}");
        assert_eq!(hits.load(Ordering::SeqCst), 2, "{status}");
    }
}

#[tokio::test]
async fn http_429_retries_once_and_does_not_open_the_breaker() {
    let fake = error_fake(StatusCode::TOO_MANY_REQUESTS);
    let hits = Arc::clone(&fake.hits);
    let auths = Arc::clone(&fake.auths);
    let base = spawn(fake).await;
    let stack = LlmStack::from_config(&common::stack_config(&[
        (LLM_BASE_URL, &base),
        (LLM_RETRIES, "1"),
    ]))
    .unwrap();
    let request = LlmRequest::new("system", "user");

    let err = stack.llm().complete(request.clone()).await.unwrap_err();
    assert_eq!(err, LlmError::Unavailable { status: 429 });
    assert!(err.is_retryable());
    assert!(!err.is_transport());
    assert!(!rendered(&err).contains(MARKER));
    assert_eq!(hits.load(Ordering::SeqCst), 2);

    let _ = stack.llm().complete(request.clone()).await.unwrap_err();
    assert_eq!(hits.load(Ordering::SeqCst), 4);
    assert!(!stack.breaker_open());
    let _ = stack.llm().complete(request).await.unwrap_err();
    assert_eq!(hits.load(Ordering::SeqCst), 6);
    assert!(!stack.breaker_open());

    let auths = lock(&auths);
    assert!(!auths.is_empty());
    assert!(auths.iter().all(|auth| auth == "Bearer test-key"));
}

#[tokio::test]
async fn http_5xx_retries_once_and_counts_toward_the_breaker() {
    let fake = error_fake(StatusCode::INTERNAL_SERVER_ERROR);
    let hits = Arc::clone(&fake.hits);
    let base = spawn(fake).await;
    let stack = LlmStack::from_config(&common::stack_config(&[(LLM_BASE_URL, &base)])).unwrap();
    let request = LlmRequest::new("system", "user");

    let err = stack.llm().complete(request.clone()).await.unwrap_err();
    assert_eq!(err, LlmError::Unavailable { status: 500 });
    assert!(err.is_transport());
    assert!(!rendered(&err).contains(MARKER));
    assert_eq!(hits.load(Ordering::SeqCst), 2);
    assert!(!stack.breaker_open());

    let err = stack.llm().complete(request.clone()).await.unwrap_err();
    assert_eq!(err, LlmError::Unavailable { status: 500 });
    assert_eq!(hits.load(Ordering::SeqCst), 4);
    assert!(stack.breaker_open());

    let err = stack.llm().complete(request).await.unwrap_err();
    assert_eq!(err, LlmError::BreakerOpen);
    assert!(!rendered(&err).contains(MARKER));
    assert_eq!(hits.load(Ordering::SeqCst), 4);
}

#[tokio::test]
async fn http_connection_refused_is_unreachable_and_trips_the_breaker() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let base = format!("http://127.0.0.1:{port}/v1");
    let stack = LlmStack::from_config(&common::stack_config(&[
        (LLM_BASE_URL, &base),
        (LLM_TIMEOUT_MS, "1000"),
    ]))
    .unwrap();
    let request = LlmRequest::new("system", "user");

    let first = stack.llm().complete(request.clone()).await.unwrap_err();
    assert_eq!(first, LlmError::Unreachable);
    assert!(!stack.breaker_open());
    let second = stack.llm().complete(request.clone()).await.unwrap_err();
    assert_eq!(second, LlmError::Unreachable);
    assert!(stack.breaker_open());
    let third = stack.llm().complete(request).await.unwrap_err();
    assert_eq!(third, LlmError::BreakerOpen);
}

#[derive(Debug, Deserialize, PartialEq)]
struct Proposal {
    id: u32,
    note: String,
}

struct Known;

impl ProposalValidator<Proposal> for Known {
    fn validate(&self, proposal: &Proposal) -> Result<(), Vec<RepairIssue>> {
        if proposal.id == 7 && !proposal.note.is_empty() {
            Ok(())
        } else {
            Err(vec![RepairIssue::Other("rejected".to_owned())])
        }
    }
}

#[tokio::test]
async fn http_json_mode_is_sent_and_fenced_json_still_parses() {
    let fenced = "```json\n{\"id\":7,\"note\":\"kept\",\"extra\":true}\n```";
    let fake = Fake {
        hits: Arc::new(AtomicUsize::new(0)),
        bodies: Arc::new(Mutex::new(Vec::new())),
        auths: Arc::new(Mutex::new(Vec::new())),
        status: StatusCode::OK,
        content: Some(fenced.to_owned()),
        error_body: None,
    };
    let bodies = Arc::clone(&fake.bodies);
    let base = spawn(fake).await;

    let object_mode = common::stack_config(&[
        (LLM_BASE_URL, &base),
        (LLM_MODEL, "test-model"),
        (LLM_TEMPERATURE, "0"),
        (LLM_JSON_MODE, "json_object"),
    ]);
    let stack = LlmStack::from_config(&object_mode).unwrap();
    let advice = run_task(
        stack.llm(),
        &Known,
        Task::new(
            "system",
            "propose",
            Proposal {
                id: 0,
                note: "rules".to_owned(),
            },
        ),
    )
    .await;
    assert_eq!(advice.origin, AdviceOrigin::Llm);
    assert!(!advice.degraded);
    assert_eq!(advice.notice, None);
    assert_eq!(
        advice.value,
        Proposal {
            id: 7,
            note: "kept".to_owned(),
        }
    );

    let none_mode = common::stack_config(&[
        (LLM_BASE_URL, &base),
        (LLM_JSON_MODE, "none"),
        (LLM_MODEL, "test-model"),
    ]);
    let schema_mode = common::stack_config(&[
        (LLM_BASE_URL, &base),
        (LLM_JSON_MODE, "json_schema"),
        (LLM_MODEL, "test-model"),
    ]);
    let request = LlmRequest::new("system", "propose");
    LlmStack::from_config(&none_mode)
        .unwrap()
        .llm()
        .complete(request.clone())
        .await
        .unwrap();
    LlmStack::from_config(&schema_mode)
        .unwrap()
        .llm()
        .complete(request)
        .await
        .unwrap();

    let bodies = lock(&bodies);
    assert_eq!(bodies.len(), 3);
    assert_eq!(bodies[0]["model"], "test-model");
    assert_eq!(bodies[0]["temperature"], 0.0);
    assert_eq!(bodies[0]["response_format"]["type"], "json_object");
    assert!(bodies[1].get("response_format").is_none());
    assert_eq!(bodies[2]["response_format"]["type"], "json_schema");
    assert!(bodies[2]["response_format"]["json_schema"]["schema"].is_object());
}
