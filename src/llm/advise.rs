use std::fmt::{self, Write};
use std::time::Duration;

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
/// Shown when the breaker is open. The banner and the path panel share this text.
pub const NOTICE_BREAKER_OPEN: &str =
    "The agent is paused after repeated failures. Retry in a moment.";

/// The longest first reply sent back in a repair. A coach reply within the
/// limits (8 items, reasons up to 200 characters) is about 2,200 characters,
/// so it goes back whole; only an oversized reply is cut.
const REPLY_CLIP: usize = 4_000;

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
    /// The specific case behind `notice`. `None` when the model reply was used.
    pub failure: Option<AdviceFailure>,
}

/// Why a coach action did not use the model reply. The panel prints [`AdviceFailure::notice`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdviceFailure {
    NotConfigured,
    KeyRejected,
    Timeout {
        limit: Option<Duration>,
        tries: Option<u32>,
    },
    Unreachable,
    Unavailable,
    Refused {
        status: u16,
    },
    BreakerOpen,
    ActionTimeout {
        limit: Duration,
    },
    BadReply,
    UnknownSkill,
}

impl AdviceFailure {
    /// The sentence the path panel shows. Banner text for the shared cases
    /// stays in the notice constants.
    pub fn notice(&self) -> String {
        match self {
            Self::NotConfigured => NOTICE_NOT_CONFIGURED.to_owned(),
            Self::KeyRejected => NOTICE_KEY_REJECTED.to_owned(),
            Self::Timeout { limit, tries } => timeout_notice(*limit, *tries),
            Self::Unreachable | Self::Unavailable => {
                "The provider is unavailable. Try again.".to_owned()
            }
            Self::Refused { status } => {
                format!("The provider refused the request (HTTP {status}). Check LLM_MODEL.")
            }
            Self::BreakerOpen => NOTICE_BREAKER_OPEN.to_owned(),
            Self::ActionTimeout { limit } => {
                format!("Stopped at the {} s limit.", format_seconds(*limit))
            }
            Self::BadReply => "The reply was not usable.".to_owned(),
            Self::UnknownSkill => {
                "The agent named a skill that is not in the catalog. Nothing was changed."
                    .to_owned()
            }
        }
    }

    fn kind(&self) -> &'static str {
        match self {
            Self::NotConfigured => "not_configured",
            Self::KeyRejected => "key_rejected",
            Self::Timeout { .. } => "timeout",
            Self::Unreachable => "unreachable",
            Self::Unavailable => "unavailable",
            Self::Refused { .. } => "refused",
            Self::BreakerOpen => "breaker_open",
            Self::ActionTimeout { .. } => "action_timeout",
            Self::BadReply => "bad_reply",
            Self::UnknownSkill => "unknown_skill",
        }
    }
}

/// Time bounds for one coach action. `tries` is one plus the configured retries.
#[derive(Debug, Clone, Copy)]
pub struct TaskLimits {
    pub overall: Duration,
    pub call_timeout: Duration,
    pub tries: u32,
}

struct CallBudget {
    call_timeout: Option<Duration>,
    tries: Option<u32>,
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

/// One problem a repair prompt lists.
///
/// [`RepairIssue::UnknownSkill`] is selected by variant. Its text is
/// `skill {id} is not in the catalog`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepairIssue {
    UnknownSkill(u32),
    Other(String),
}

impl fmt::Display for RepairIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownSkill(id) => write!(f, "skill {id} is not in the catalog"),
            Self::Other(text) => f.write_str(text),
        }
    }
}

/// Semantic check for one task. The path coach implements this.
pub trait ProposalValidator<T>: Send + Sync {
    fn validate(&self, proposal: &T) -> Result<(), Vec<RepairIssue>>;
}

/// Propose, parse, validate, and at most one repair. Then the rules fallback.
///
/// The repair resends the first reply as the model's assistant turn and lists
/// the problems. A transport error does not ask for a repair. At most two
/// model calls run.
pub async fn run_task<T, V, L>(llm: &L, validator: &V, task: Task<T>) -> Advice<T>
where
    T: DeserializeOwned,
    V: ProposalValidator<T> + ?Sized,
    L: Llm + ?Sized,
{
    run_loop(
        llm,
        validator,
        task,
        CallBudget {
            call_timeout: None,
            tries: None,
        },
    )
    .await
}

/// [`run_task`] bounded by `limits.overall`. Dropping the future cancels the in-flight call.
///
/// On expiry the rules fallback is returned with [`AdviceFailure::ActionTimeout`] and
/// [`NOTICE_DEGRADED`]. The per-call limit is `limits.call_timeout`. The overall
/// limit is `limits.overall`, including a fraction of a second.
pub async fn run_task_within<T, V, L>(
    llm: &L,
    validator: &V,
    task: Task<T>,
    limits: TaskLimits,
) -> Advice<T>
where
    T: DeserializeOwned + Clone,
    V: ProposalValidator<T> + ?Sized,
    L: Llm + ?Sized,
{
    let fallback = task.fallback.clone();
    let limit = limits.overall;
    let budget = CallBudget {
        call_timeout: Some(limits.call_timeout),
        tries: Some(limits.tries),
    };
    match tokio::time::timeout(limits.overall, run_loop(llm, validator, task, budget)).await {
        Ok(advice) => advice,
        Err(_elapsed) => {
            tracing::warn!(kind = "action_timeout", "agent action stopped");
            rules(
                fallback,
                NOTICE_DEGRADED,
                Some(AdviceFailure::ActionTimeout { limit }),
            )
        }
    }
}

async fn run_loop<T, V, L>(llm: &L, validator: &V, task: Task<T>, budget: CallBudget) -> Advice<T>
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
        Err(err) => return failed(fallback, &err, &budget),
    };
    match interpret(&first.content, validator) {
        Ok(value) => from_model(value),
        Err(rejection) => {
            log_rejected("first", &rejection);
            // The first reply goes back as the model's own turn, so the model
            // corrects its answer instead of reading it as quoted data.
            let repair = LlmRequest::new(system, repair_user(&rejection.problems))
                .with_turn(user, clip(&first.content, REPLY_CLIP));
            match llm.complete(repair).await {
                Ok(response) => match interpret(&response.content, validator) {
                    Ok(value) => from_model(value),
                    Err(rejection) => {
                        log_rejected("repair", &rejection);
                        let failure = if names_unknown_skill(&rejection.problems) {
                            AdviceFailure::UnknownSkill
                        } else {
                            AdviceFailure::BadReply
                        };
                        tracing::warn!(kind = failure.kind(), "agent fell back to rules");
                        rules(fallback, NOTICE_DEGRADED, Some(failure))
                    }
                },
                Err(err) => failed(fallback, &err, &budget),
            }
        }
    }
}

fn failed<T>(value: T, err: &LlmError, budget: &CallBudget) -> Advice<T> {
    let failure = failure_for(err, budget);
    tracing::warn!(kind = failure.kind(), "agent fell back to rules");
    rules(value, notice_for(err), Some(failure))
}

fn failure_for(err: &LlmError, budget: &CallBudget) -> AdviceFailure {
    match err {
        LlmError::NotConfigured => AdviceFailure::NotConfigured,
        LlmError::KeyRejected => AdviceFailure::KeyRejected,
        LlmError::Timeout => AdviceFailure::Timeout {
            limit: budget.call_timeout,
            tries: budget.tries,
        },
        LlmError::Unreachable => AdviceFailure::Unreachable,
        LlmError::Unavailable { .. } => AdviceFailure::Unavailable,
        LlmError::BadStatus { status } => AdviceFailure::Refused { status: *status },
        LlmError::NoCompletion => AdviceFailure::BadReply,
        LlmError::BreakerOpen => AdviceFailure::BreakerOpen,
    }
}

fn names_unknown_skill(problems: &[RepairIssue]) -> bool {
    problems
        .iter()
        .any(|problem| matches!(problem, RepairIssue::UnknownSkill(_)))
}

fn timeout_notice(limit: Option<Duration>, tries: Option<u32>) -> String {
    match (limit, tries) {
        (Some(limit), Some(tries)) => format!(
            "The model call timed out (limit {} s, {}).",
            format_seconds(limit),
            tries_phrase(tries)
        ),
        (Some(limit), None) => {
            format!(
                "The model call timed out (limit {} s).",
                format_seconds(limit)
            )
        }
        (None, Some(tries)) => format!("The model call timed out ({}).", tries_phrase(tries)),
        (None, None) => "The model call timed out.".to_owned(),
    }
}

/// Whole seconds stay whole. 500 ms is `0.5`, never `0`.
fn format_seconds(limit: Duration) -> String {
    let millis = limit.as_millis();
    let whole = millis / 1000;
    let frac = millis % 1000;
    if frac == 0 {
        whole.to_string()
    } else {
        let mut digits = format!("{frac:03}");
        while digits.ends_with('0') {
            digits.pop();
        }
        format!("{whole}.{digits}")
    }
}

fn tries_phrase(tries: u32) -> String {
    if tries == 1 {
        "1 try".to_owned()
    } else {
        format!("{tries} tries")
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
        | LlmError::NoCompletion
        | LlmError::BreakerOpen => NOTICE_DEGRADED,
    }
}

fn rules<T>(value: T, notice: &'static str, failure: Option<AdviceFailure>) -> Advice<T> {
    Advice {
        value,
        origin: AdviceOrigin::Rules,
        degraded: true,
        notice: Some(notice),
        failure,
    }
}

fn from_model<T>(value: T) -> Advice<T> {
    Advice {
        value,
        origin: AdviceOrigin::Llm,
        degraded: false,
        notice: None,
        failure: None,
    }
}

/// Why one reply was not used: the check that failed, and the problems the
/// repair lists.
struct Rejection {
    check: Check,
    problems: Vec<RepairIssue>,
}

/// The check that rejected a reply. The log names it; the repair lists the
/// problems instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Check {
    NoObject,
    InvalidJson,
    NotObject,
    Fields,
    UnknownSkill,
    Validation,
}

impl Check {
    fn as_str(self) -> &'static str {
        match self {
            Self::NoObject => "no_object",
            Self::InvalidJson => "invalid_json",
            Self::NotObject => "not_object",
            Self::Fields => "fields",
            Self::UnknownSkill => "unknown_skill",
            Self::Validation => "validation",
        }
    }
}

impl From<ParseError> for Check {
    fn from(err: ParseError) -> Self {
        match err {
            ParseError::NoObject => Self::NoObject,
            ParseError::Invalid => Self::InvalidJson,
            ParseError::NotObject => Self::NotObject,
            ParseError::Fields => Self::Fields,
        }
    }
}

fn interpret<T, V>(content: &str, validator: &V) -> Result<T, Rejection>
where
    T: DeserializeOwned,
    V: ProposalValidator<T> + ?Sized,
{
    let value = parse_json_object(content).map_err(|err: ParseError| Rejection {
        check: err.into(),
        problems: vec![RepairIssue::Other(err.to_string())],
    })?;
    match validator.validate(&value) {
        Ok(()) => Ok(value),
        Err(problems) if problems.is_empty() => Err(Rejection {
            check: Check::Validation,
            problems: vec![RepairIssue::Other("the reply failed validation".to_owned())],
        }),
        Err(problems) => Err(Rejection {
            check: if names_unknown_skill(&problems) {
                Check::UnknownSkill
            } else {
                Check::Validation
            },
            problems,
        }),
    }
}

/// Names the check that rejected a reply. The reply and the problem text are
/// never logged.
fn log_rejected(attempt: &'static str, rejection: &Rejection) {
    tracing::warn!(
        attempt,
        check = rejection.check.as_str(),
        problems = rejection.problems.len(),
        "agent reply rejected"
    );
}

/// The follow-up after the model's first reply. It may drop an item it cannot
/// fix; the whole reply is still parsed and validated again.
fn repair_user(problems: &[RepairIssue]) -> String {
    let mut text = String::from(
        "That reply could not be used. Fix these and reply with one JSON object only. Leave out any item you cannot fix:\n",
    );
    if problems.is_empty() {
        let _ = writeln!(text, "- the reply failed validation");
    } else {
        for problem in problems {
            let _ = writeln!(text, "- {problem}");
        }
    }
    text
}

/// The first `max_chars` characters of `text`, cut on a char boundary.
pub(crate) fn clip(text: &str, max_chars: usize) -> &str {
    text.char_indices()
        .nth(max_chars)
        .map_or(text, |(end, _)| &text[..end])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::llm::{Llm, LlmError, LlmResponse, ScriptedLlm, Turn};
    use async_trait::async_trait;
    use serde::Deserialize;

    #[derive(Debug, Clone, Deserialize, PartialEq)]
    struct Sample {
        id: u32,
    }

    struct Allow(u32);

    impl ProposalValidator<Sample> for Allow {
        fn validate(&self, proposal: &Sample) -> Result<(), Vec<RepairIssue>> {
            if proposal.id == self.0 {
                Ok(())
            } else {
                Err(vec![RepairIssue::Other(format!(
                    "unknown id {}",
                    proposal.id
                ))])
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
        assert!(requests[0].history.is_empty());
        assert!(requests[1].user.contains("unknown id 9"));
        assert!(requests[1]
            .user
            .contains("Leave out any item you cannot fix"));
        assert_eq!(requests[1].system, "system");
        assert_eq!(
            requests[1].history,
            vec![Turn {
                user: "propose an id".to_owned(),
                assistant: "{\"id\":9}".to_owned(),
            }]
        );
    }

    struct LogWriter(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for LogWriter {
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

    #[tokio::test(flavor = "current_thread")]
    async fn a_rejected_reply_logs_the_check_but_no_reply_text() {
        let buffer = std::sync::Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
        let sink = std::sync::Arc::clone(&buffer);
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_ansi(false)
            .with_writer(move || LogWriter(std::sync::Arc::clone(&sink)))
            .finish();
        let _guard = tracing::subscriber::set_default(subscriber);

        let marker = "reply-text-marker";
        let script = ScriptedLlm::steps(vec![
            Ok(LlmResponse::new(format!("{marker} without an object"))),
            Ok(LlmResponse::new(format!(
                "{{\"id\":9,\"note\":\"{marker}\"}}"
            ))),
        ]);
        let advice = run_task(&script, &Allow(4), sample_task(1)).await;
        assert_eq!(advice.failure, Some(AdviceFailure::BadReply));

        let unknown = ScriptedLlm::always(Ok(LlmResponse::new("{\"id\":9}")));
        let advice = run_task(&unknown, &RejectUnknown, sample_task(1)).await;
        assert_eq!(advice.failure, Some(AdviceFailure::UnknownSkill));

        let text = String::from_utf8(
            buffer
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone(),
        )
        .unwrap_or_default();
        let rejected: Vec<&str> = text
            .lines()
            .filter(|line| line.contains("agent reply rejected"))
            .collect();
        assert_eq!(rejected.len(), 4, "{text}");
        assert!(rejected[0].contains("first") && rejected[0].contains("no_object"));
        assert!(rejected[1].contains("repair") && rejected[1].contains("validation"));
        assert!(rejected[2].contains("first") && rejected[2].contains("unknown_skill"));
        assert!(rejected[3].contains("repair") && rejected[3].contains("unknown_skill"));
        for secret in [marker, "unknown id 9", "skill 9 is not in the catalog"] {
            assert!(!text.contains(secret), "logs contain {secret}");
        }
    }

    #[tokio::test]
    async fn the_repair_resends_a_long_first_reply_clipped() {
        let long = format!("{{\"id\":9,\"note\":\"{}\"}}", "x".repeat(REPLY_CLIP * 2));
        let script = ScriptedLlm::steps(vec![
            Ok(LlmResponse::new(long)),
            Ok(LlmResponse::new("{\"id\":4}")),
        ]);
        let advice = run_task(&script, &Allow(4), sample_task(1)).await;
        assert_eq!(advice.value.id, 4);
        let requests = script.requests();
        assert_eq!(requests[1].history.len(), 1);
        assert_eq!(requests[1].history[0].assistant.chars().count(), REPLY_CLIP);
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
        let text = advice.failure.expect("failure").notice();
        assert_eq!(text, "The model call timed out.");
        assert!(!text.contains("0 s"));
    }

    #[tokio::test]
    async fn a_reply_without_a_completion_is_not_usable() {
        let script = ScriptedLlm::always(Err(LlmError::NoCompletion));
        let advice = run_task(&script, &Allow(4), sample_task(1)).await;
        assert_eq!(advice.value.id, 1);
        assert!(advice.degraded);
        assert_eq!(advice.notice, Some(NOTICE_DEGRADED));
        assert_eq!(advice.failure, Some(AdviceFailure::BadReply));
        assert_eq!(script.calls(), 1);
    }

    #[tokio::test]
    async fn a_fractional_call_limit_is_not_printed_as_zero() {
        let script = ScriptedLlm::always(Err(LlmError::Timeout));
        let advice = run_task_within(
            &script,
            &Allow(4),
            sample_task(1),
            TaskLimits {
                overall: Duration::from_secs(2),
                call_timeout: Duration::from_millis(500),
                tries: 1,
            },
        )
        .await;
        assert_eq!(
            advice.failure.expect("failure").notice(),
            "The model call timed out (limit 0.5 s, 1 try)."
        );
    }

    struct Hang;

    #[async_trait]
    impl Llm for Hang {
        async fn complete(&self, _request: LlmRequest) -> Result<LlmResponse, LlmError> {
            std::future::pending().await
        }
    }

    #[tokio::test]
    async fn an_action_limit_under_one_second_is_not_printed_as_zero() {
        let advice = run_task_within(
            &Hang,
            &Allow(4),
            sample_task(1),
            TaskLimits {
                overall: Duration::from_millis(500),
                call_timeout: Duration::from_secs(30),
                tries: 1,
            },
        )
        .await;
        let text = advice.failure.expect("failure").notice();
        assert_eq!(text, "Stopped at the 0.5 s limit.");
        assert!(!text.contains("0 s"));
        assert_eq!(advice.notice, Some(NOTICE_DEGRADED));
    }

    #[test]
    fn failure_notices_name_the_case() {
        assert_eq!(AdviceFailure::NotConfigured.notice(), NOTICE_NOT_CONFIGURED);
        assert_eq!(AdviceFailure::KeyRejected.notice(), NOTICE_KEY_REJECTED);
        assert_eq!(
            AdviceFailure::Timeout {
                limit: Some(Duration::from_secs(8)),
                tries: Some(2),
            }
            .notice(),
            "The model call timed out (limit 8 s, 2 tries)."
        );
        assert_eq!(
            AdviceFailure::Timeout {
                limit: Some(Duration::from_secs(8)),
                tries: Some(1),
            }
            .notice(),
            "The model call timed out (limit 8 s, 1 try)."
        );
        assert_eq!(
            AdviceFailure::Timeout {
                limit: Some(Duration::from_millis(500)),
                tries: Some(1),
            }
            .notice(),
            "The model call timed out (limit 0.5 s, 1 try)."
        );
        assert_eq!(
            AdviceFailure::Timeout {
                limit: Some(Duration::from_millis(1500)),
                tries: Some(2),
            }
            .notice(),
            "The model call timed out (limit 1.5 s, 2 tries)."
        );
        let unspecified = AdviceFailure::Timeout {
            limit: None,
            tries: None,
        }
        .notice();
        assert_eq!(unspecified, "The model call timed out.");
        assert!(!unspecified.contains("0 s"));
        let unavailable = "The provider is unavailable. Try again.";
        assert_eq!(AdviceFailure::Unreachable.notice(), unavailable);
        assert_eq!(AdviceFailure::Unavailable.notice(), unavailable);
        assert_eq!(
            AdviceFailure::Refused { status: 404 }.notice(),
            "The provider refused the request (HTTP 404). Check LLM_MODEL."
        );
        assert_eq!(AdviceFailure::BreakerOpen.notice(), NOTICE_BREAKER_OPEN);
        assert_eq!(
            AdviceFailure::ActionTimeout {
                limit: Duration::from_secs(8),
            }
            .notice(),
            "Stopped at the 8 s limit."
        );
        assert_eq!(
            AdviceFailure::ActionTimeout {
                limit: Duration::from_millis(500),
            }
            .notice(),
            "Stopped at the 0.5 s limit."
        );
        assert_eq!(
            AdviceFailure::BadReply.notice(),
            "The reply was not usable."
        );
        assert_eq!(
            AdviceFailure::UnknownSkill.notice(),
            "The agent named a skill that is not in the catalog. Nothing was changed."
        );
    }

    struct RejectUnknown;

    impl ProposalValidator<Sample> for RejectUnknown {
        fn validate(&self, proposal: &Sample) -> Result<(), Vec<RepairIssue>> {
            Err(vec![RepairIssue::UnknownSkill(proposal.id)])
        }
    }

    struct CatalogSentence;

    impl ProposalValidator<Sample> for CatalogSentence {
        fn validate(&self, _proposal: &Sample) -> Result<(), Vec<RepairIssue>> {
            Err(vec![RepairIssue::Other(
                "skill 9 is not in the catalog".to_owned(),
            )])
        }
    }

    #[test]
    fn an_unknown_skill_issue_names_the_id() {
        assert_eq!(
            RepairIssue::UnknownSkill(999999).to_string(),
            "skill 999999 is not in the catalog"
        );
    }

    #[tokio::test]
    async fn an_unknown_skill_issue_is_not_a_bad_reply() {
        let script = ScriptedLlm::always(Ok(LlmResponse::new("{\"id\":9}")));
        let advice = run_task(&script, &RejectUnknown, sample_task(1)).await;
        assert_eq!(advice.failure, Some(AdviceFailure::UnknownSkill));
        assert_eq!(
            advice.failure.expect("failure").notice(),
            "The agent named a skill that is not in the catalog. Nothing was changed."
        );
        assert_eq!(script.calls(), 2);
        let repair = &script.requests()[1].user;
        assert!(repair.contains("skill 9 is not in the catalog"));
    }

    #[tokio::test]
    async fn the_catalog_sentence_alone_stays_a_bad_reply() {
        let script = ScriptedLlm::always(Ok(LlmResponse::new("{\"id\":9}")));
        let advice = run_task(&script, &CatalogSentence, sample_task(1)).await;
        assert_eq!(advice.failure, Some(AdviceFailure::BadReply));
        assert_eq!(script.calls(), 2);
    }
}
