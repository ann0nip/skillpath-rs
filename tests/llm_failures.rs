mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use learning_path_service::config::{
    ChaosMode, LLM_BREAKER_THRESHOLD, LLM_RETRIES, LLM_TIMEOUT_MS,
};
use learning_path_service::llm::{
    run_task, run_task_within, AdviceFailure, AdviceOrigin, Llm, LlmError, LlmRequest, LlmResponse,
    LlmStack, ProposalValidator, RepairIssue, ScriptedLlm, Task, TaskLimits, NOTICE_DEGRADED,
    NOTICE_KEY_REJECTED, NOTICE_NOT_CONFIGURED,
};
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize, PartialEq)]
struct Proposal {
    id: u32,
}

struct KnownIds(&'static [u32]);

impl ProposalValidator<Proposal> for KnownIds {
    fn validate(&self, proposal: &Proposal) -> Result<(), Vec<RepairIssue>> {
        if self.0.contains(&proposal.id) {
            Ok(())
        } else {
            Err(vec![RepairIssue::Other(format!(
                "unknown id {}",
                proposal.id
            ))])
        }
    }
}

fn task() -> Task<Proposal> {
    Task::new("reply with one json object", "propose", Proposal { id: 1 })
}

fn validator() -> KnownIds {
    KnownIds(&[1])
}

#[tokio::test]
async fn llm_timeout_falls_back() {
    let script = ScriptedLlm::always(Err(LlmError::Timeout));
    let stack = LlmStack::with_provider(&common::stack_config(&[]), script.clone());
    let advice = run_task(stack.llm(), &validator(), task()).await;
    assert_eq!(advice.value, Proposal { id: 1 });
    assert_eq!(advice.origin, AdviceOrigin::Rules);
    assert!(advice.degraded);
    assert_eq!(advice.notice, Some(NOTICE_DEGRADED));
    assert_eq!(script.calls(), 2);
}

#[tokio::test]
async fn llm_server_error_retries_then_falls_back() {
    for status in [500u16, 429] {
        let script = ScriptedLlm::always(Err(LlmError::Unavailable { status }));
        let stack = LlmStack::with_provider(&common::stack_config(&[]), script.clone());
        let advice = run_task(stack.llm(), &validator(), task()).await;
        assert_eq!(advice.origin, AdviceOrigin::Rules, "{status}");
        assert!(advice.degraded, "{status}");
        assert_eq!(advice.notice, Some(NOTICE_DEGRADED), "{status}");
        assert_eq!(script.calls(), 2, "{status}");
        assert!(!stack.breaker_open(), "{status}");
    }
}

#[tokio::test]
async fn llm_unreachable_falls_back() {
    let script = ScriptedLlm::always(Err(LlmError::Unreachable));
    let stack = LlmStack::with_provider(&common::stack_config(&[]), script.clone());
    let advice = run_task(stack.llm(), &validator(), task()).await;
    assert_eq!(advice.origin, AdviceOrigin::Rules);
    assert!(advice.degraded);
    assert_eq!(script.calls(), 1);
    assert!(!stack.breaker_open());

    let again = run_task(stack.llm(), &validator(), task()).await;
    assert!(again.degraded);
    assert_eq!(script.calls(), 2);
    assert!(stack.breaker_open());
}

#[tokio::test]
async fn llm_garbage_repairs_then_falls_back() {
    let script = ScriptedLlm::always(Ok(LlmResponse::new("this is not json")));
    let stack = LlmStack::with_provider(&common::stack_config(&[]), script.clone());
    let advice = run_task(stack.llm(), &validator(), task()).await;
    assert_eq!(advice.value, Proposal { id: 1 });
    assert_eq!(advice.origin, AdviceOrigin::Rules);
    assert!(advice.degraded);
    assert_eq!(advice.notice, Some(NOTICE_DEGRADED));
    assert_eq!(script.calls(), 2);
    let requests = script.requests();
    assert_eq!(requests.len(), 2);
    assert!(requests[1].user.contains("no JSON object"));
}

#[tokio::test]
async fn breaker_open_skips_llm() {
    let script = ScriptedLlm::always(Err(LlmError::Unreachable));
    let stack = LlmStack::with_provider(&common::stack_config(&[]), script.clone());
    let _ = run_task(stack.llm(), &validator(), task()).await;
    let _ = run_task(stack.llm(), &validator(), task()).await;
    assert_eq!(script.calls(), 2);
    assert!(stack.breaker_open());

    let started = std::time::Instant::now();
    let advice = run_task(stack.llm(), &validator(), task()).await;
    assert!(started.elapsed() < std::time::Duration::from_secs(1));
    assert_eq!(script.calls(), 2);
    assert_eq!(advice.origin, AdviceOrigin::Rules);
    assert!(advice.degraded);
    assert_eq!(advice.value, Proposal { id: 1 });
}

#[tokio::test]
async fn llm_not_configured_runs_on_rules() {
    let config = common::config(&[]);
    let stack = LlmStack::from_config(&config).unwrap();
    let advice = run_task(stack.llm(), &validator(), task()).await;
    assert_eq!(advice.notice, Some(NOTICE_NOT_CONFIGURED));
    assert_eq!(advice.origin, AdviceOrigin::Rules);
    assert!(advice.degraded);
    assert_eq!(advice.value, Proposal { id: 1 });
    assert_eq!(stack.notice(), Some(NOTICE_NOT_CONFIGURED));
    let err = stack
        .llm()
        .complete(LlmRequest::new("system", "user"))
        .await
        .unwrap_err();
    assert_eq!(err, LlmError::NotConfigured);
}

#[tokio::test]
async fn llm_key_rejected_falls_back() {
    let script = ScriptedLlm::always(Err(LlmError::KeyRejected));
    let stack = LlmStack::with_provider(&common::stack_config(&[]), script.clone());
    let first = run_task(stack.llm(), &validator(), task()).await;
    assert_eq!(first.notice, Some(NOTICE_KEY_REJECTED));
    assert_eq!(first.origin, AdviceOrigin::Rules);
    assert!(first.degraded);
    assert_eq!(first.value, Proposal { id: 1 });
    assert_eq!(script.calls(), 1);
    assert!(stack.key_rejected());

    let second = run_task(stack.llm(), &validator(), task()).await;
    assert_eq!(second.notice, Some(NOTICE_KEY_REJECTED));
    assert_eq!(script.calls(), 1);

    stack.set_chaos(ChaosMode::Ok);
    assert!(!stack.key_rejected());
    let third = run_task(stack.llm(), &validator(), task()).await;
    assert_eq!(third.notice, Some(NOTICE_KEY_REJECTED));
    assert_eq!(script.calls(), 2);
    let fourth = run_task(stack.llm(), &validator(), task()).await;
    assert_eq!(fourth.notice, Some(NOTICE_KEY_REJECTED));
    assert_eq!(script.calls(), 2);
}

/// The first call waits until the action limit drops it. A threshold of 1 would
/// open the breaker if that cancellation were recorded as a transport failure.
#[derive(Clone)]
struct HangThenOk {
    calls: Arc<AtomicUsize>,
}

impl HangThenOk {
    fn new() -> Self {
        Self {
            calls: Arc::new(AtomicUsize::new(0)),
        }
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl Llm for HangThenOk {
    async fn complete(&self, _request: LlmRequest) -> Result<LlmResponse, LlmError> {
        let call = self.calls.fetch_add(1, Ordering::SeqCst);
        if call == 0 {
            std::future::pending::<()>().await;
        }
        Ok(LlmResponse::new("{\"id\":1}"))
    }
}

#[tokio::test]
async fn action_timeout_leaves_the_breaker_usable() {
    let script = HangThenOk::new();
    let config = common::stack_config(&[
        (LLM_TIMEOUT_MS, "30000"),
        (LLM_RETRIES, "0"),
        (LLM_BREAKER_THRESHOLD, "1"),
    ]);
    let stack = LlmStack::with_provider(&config, script.clone());
    let advice = run_task_within(
        stack.llm(),
        &validator(),
        task(),
        TaskLimits {
            overall: Duration::from_secs(1),
            call_timeout: Duration::from_secs(30),
            tries: 1,
        },
    )
    .await;
    assert_eq!(advice.notice, Some(NOTICE_DEGRADED));
    assert_eq!(advice.origin, AdviceOrigin::Rules);
    assert!(advice.degraded);
    assert_eq!(
        advice.failure,
        Some(AdviceFailure::ActionTimeout {
            limit: Duration::from_secs(1),
        })
    );
    assert_eq!(advice.value, Proposal { id: 1 });
    assert!(!stack.breaker_open());
    assert_eq!(script.calls(), 1);

    let again = run_task_within(
        stack.llm(),
        &validator(),
        task(),
        TaskLimits {
            overall: Duration::from_secs(2),
            call_timeout: Duration::from_secs(30),
            tries: 1,
        },
    )
    .await;
    assert!(!again.degraded);
    assert_eq!(again.origin, AdviceOrigin::Llm);
    assert!(again.failure.is_none());
    assert_eq!(again.value, Proposal { id: 1 });
    assert!(!stack.breaker_open());
    assert_eq!(script.calls(), 2);
}
