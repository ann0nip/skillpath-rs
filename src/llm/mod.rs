//! LLM advisor: OpenAI-compatible client, failure-handling decorators and the agent loop.
//!
//! Outermost first: rejected-key gate, breaker, retry, timeout, chaos, provider.
//! Chaos wraps the provider, so the outer layers see injected faults as real ones.
//! The breaker wraps retry, so one action counts as one failure after its retries.
//! A missing key does not build a client.

mod advise;
mod client;
mod decorate;
mod error;
mod mock;
mod parse;
mod stack;
#[cfg(test)]
mod test_logs;
mod types;

pub(crate) use advise::clip;
pub use advise::{
    run_task, run_task_within, Advice, AdviceFailure, AdviceOrigin, ProposalValidator, RepairIssue,
    Task, TaskLimits, NOTICE_BREAKER_OPEN, NOTICE_DEGRADED, NOTICE_KEY_REJECTED,
    NOTICE_NOT_CONFIGURED,
};
pub use client::OpenAiCompat;
pub use decorate::{Breaker, Chaos, KeyGate, Retry, Timeout, CHAOS_BAD_IDS, CHAOS_GARBAGE};
pub use error::LlmError;
pub use mock::ScriptedLlm;
pub use parse::{parse_json_object, ParseError};
pub use stack::{LlmShared, LlmStack};
pub use types::{Llm, LlmRequest, LlmResponse, Turn};
