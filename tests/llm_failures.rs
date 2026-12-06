mod common;

use learning_path_service::config::ChaosMode;
use learning_path_service::llm::{
    run_task, AdviceOrigin, LlmError, LlmRequest, LlmResponse, LlmStack, ProposalValidator,
    ScriptedLlm, Task, NOTICE_DEGRADED, NOTICE_KEY_REJECTED, NOTICE_NOT_CONFIGURED,
};
use serde::Deserialize;

#[derive(Debug, Deserialize, PartialEq)]
struct Proposal {
    id: u32,
}

struct KnownIds(&'static [u32]);

impl ProposalValidator<Proposal> for KnownIds {
    fn validate(&self, proposal: &Proposal) -> Result<(), Vec<String>> {
        if self.0.contains(&proposal.id) {
            Ok(())
        } else {
            Err(vec![format!("unknown id {}", proposal.id)])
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
