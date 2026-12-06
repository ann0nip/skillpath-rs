use serde::de::DeserializeOwned;

use super::error::LlmError;
use super::parse::{parse_json_object, ParseError};
use super::types::{Llm, LlmRequest};

/// Shown when no API key was configured. No client was built.
pub const NOTICE_NOT_CONFIGURED: &str = "LLM not configured, running on rules";
/// Shown after HTTP 401 or 403. Further calls stop until restart or a chaos change.
pub const NOTICE_KEY_REJECTED: &str = "LLM key rejected, running on rules";
/// Shown when a call fails or the reply is still unusable after one repair.
pub const NOTICE_DEGRADED: &str = "Agent unavailable — showing rule-based results";

const REPLY_CLIP: usize = 2_000;

/// Where the value in an [`Advice`] came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdviceOrigin {
    Llm,
    Rules,
}

/// The outcome of one user action. `degraded` is set whenever the fallback is used.
#[derive(Debug, PartialEq, Eq)]
pub struct Advice<T> {
    pub value: T,
    pub origin: AdviceOrigin,
    pub degraded: bool,
    /// User-facing status. `None` when the model reply was used.
    pub notice: Option<&'static str>,
}

/// One LLM task. `fallback` is the deterministic result, computed by the caller.
pub struct Task<T> {
    pub system: String,
    pub user: String,
    pub fallback: T,
}

impl<T> Task<T> {
    pub fn new(system: impl Into<String>, user: impl Into<String>, fallback: T) -> Self {
        Self {
            system: system.into(),
            user: user.into(),
            fallback,
        }
    }
}

/// Semantic check for one task. The domain implements this in a later step.
pub trait ProposalValidator<T>: Send + Sync {
    fn validate(&self, proposal: &T) -> Result<(), Vec<String>>;
}

/// Propose, parse, validate, and at most one repair. Then the rules fallback.
///
/// A transport error does not ask for a repair. At most two model calls run.
pub async fn run_task<T, V, L>(llm: &L, validator: &V, task: Task<T>) -> Advice<T>
where
    T: DeserializeOwned,
    V: ProposalValidator<T> + ?Sized,
    L: Llm + ?Sized,
{
    let Task {
        system,
        user,
        fallback,
    } = task;
    let first = match llm
        .complete(LlmRequest::new(system.clone(), user.clone()))
        .await
    {
        Ok(response) => response,
        Err(err) => return rules(fallback, notice_for(&err)),
    };
    match interpret(&first.content, validator) {
        Ok(value) => from_model(value),
        Err(problems) => {
            let repair = LlmRequest::new(system, repair_user(&user, &first.content, &problems));
            match llm.complete(repair).await {
                Ok(response) => match interpret(&response.content, validator) {
                    Ok(value) => from_model(value),
                    Err(_) => rules(fallback, NOTICE_DEGRADED),
                },
                Err(err) => rules(fallback, notice_for(&err)),
            }
        }
    }
}

fn notice_for(err: &LlmError) -> &'static str {
    match err {
        LlmError::NotConfigured => NOTICE_NOT_CONFIGURED,
        LlmError::KeyRejected => NOTICE_KEY_REJECTED,
        LlmError::Timeout
        | LlmError::Unreachable
        | LlmError::Unavailable { .. }
        | LlmError::BadStatus { .. }
        | LlmError::BreakerOpen => NOTICE_DEGRADED,
    }
}

fn rules<T>(value: T, notice: &'static str) -> Advice<T> {
    Advice {
        value,
        origin: AdviceOrigin::Rules,
        degraded: true,
        notice: Some(notice),
    }
}

fn from_model<T>(value: T) -> Advice<T> {
    Advice {
        value,
        origin: AdviceOrigin::Llm,
        degraded: false,
        notice: None,
    }
}

fn interpret<T, V>(content: &str, validator: &V) -> Result<T, Vec<String>>
where
    T: DeserializeOwned,
    V: ProposalValidator<T> + ?Sized,
{
    let value =
        parse_json_object(content).map_err(|err: ParseError| vec![err.message().to_owned()])?;
    match validator.validate(&value) {
        Ok(()) => Ok(value),
        Err(problems) if problems.is_empty() => Err(vec!["the reply failed validation".to_owned()]),
        Err(problems) => Err(problems),
    }
}

fn repair_user(original_user: &str, previous: &str, problems: &[String]) -> String {
    let previous = clip(previous, REPLY_CLIP);
    let mut text = format!(
        "{original_user}\n\nThe previous reply could not be used.\nPrevious reply:\n{previous}\n\nFix these and reply with one JSON object only:\n"
    );
    if problems.is_empty() {
        text.push_str("- the reply failed validation\n");
    } else {
        for problem in problems {
            text.push_str("- ");
            text.push_str(problem);
            text.push('\n');
        }
    }
    text
}

fn clip(text: &str, max_chars: usize) -> &str {
    let end = text
        .char_indices()
        .nth(max_chars)
        .map(|(index, _)| index)
        .unwrap_or(text.len());
    &text[..end]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::{LlmError, LlmResponse, ScriptedLlm};
    use serde::Deserialize;

    #[derive(Debug, Deserialize, PartialEq)]
    struct Sample {
        id: u32,
    }

    struct Allow(u32);

    impl ProposalValidator<Sample> for Allow {
        fn validate(&self, proposal: &Sample) -> Result<(), Vec<String>> {
            if proposal.id == self.0 {
                Ok(())
            } else {
                Err(vec![format!("unknown id {}", proposal.id)])
            }
        }
    }

    fn sample_task(fallback: u32) -> Task<Sample> {
        Task::new("system", "propose an id", Sample { id: fallback })
    }

    #[tokio::test]
    async fn valid_reply_is_used() {
        let script = ScriptedLlm::steps(vec![Ok(LlmResponse::new("{\"id\":4}"))]);
        let advice = run_task(&script, &Allow(4), sample_task(1)).await;
        assert_eq!(advice.value, Sample { id: 4 });
        assert_eq!(advice.origin, AdviceOrigin::Llm);
        assert!(!advice.degraded);
        assert_eq!(advice.notice, None);
        assert_eq!(script.calls(), 1);
    }

    #[tokio::test]
    async fn one_repair_can_recover_an_unknown_id() {
        let script = ScriptedLlm::steps(vec![
            Ok(LlmResponse::new("{\"id\":9}")),
            Ok(LlmResponse::new("{\"id\":4,\"extra\":1}")),
        ]);
        let advice = run_task(&script, &Allow(4), sample_task(1)).await;
        assert_eq!(advice.value.id, 4);
        assert!(!advice.degraded);
        assert_eq!(script.calls(), 2);
        let requests = script.requests();
        assert!(requests[1].user.contains("unknown id 9"));
    }

    #[tokio::test]
    async fn transport_error_does_not_repair() {
        let script = ScriptedLlm::steps(vec![
            Err(LlmError::Timeout),
            Ok(LlmResponse::new("{\"id\":4}")),
        ]);
        let advice = run_task(&script, &Allow(4), sample_task(1)).await;
        assert_eq!(advice.value.id, 1);
        assert!(advice.degraded);
        assert_eq!(advice.notice, Some(NOTICE_DEGRADED));
        assert_eq!(script.calls(), 1);
    }
}
