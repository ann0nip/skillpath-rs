use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::Arc;

use async_trait::async_trait;

use crate::config::{ChaosMode, Config};

use super::advise::{NOTICE_BREAKER_OPEN, NOTICE_KEY_REJECTED, NOTICE_NOT_CONFIGURED};
use super::client::OpenAiCompat;
use super::decorate::{Breaker, BreakerState, Chaos, KeyGate, Retry, Timeout};
use super::error::LlmError;
use super::types::{Llm, LlmRequest, LlmResponse};

/// Handle shared by the decorators. Changing chaos closes the breaker and
/// clears a rejected key, which is the dev-toggle reset.
#[derive(Clone)]
pub struct LlmShared {
    configured: bool,
    chaos: Arc<AtomicU8>,
    breaker: Arc<BreakerState>,
    key_rejected: Arc<AtomicBool>,
}

impl LlmShared {
    fn new(config: &crate::config::LlmConfig, configured: bool) -> Self {
        Self {
            configured,
            chaos: Arc::new(AtomicU8::new(config.chaos.as_u8())),
            breaker: Arc::new(BreakerState::new(
                config.breaker_threshold,
                config.breaker_cooldown,
            )),
            key_rejected: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn set_chaos(&self, mode: ChaosMode) {
        self.chaos.store(mode.as_u8(), Ordering::Release);
        self.breaker.reset();
        self.key_rejected.store(false, Ordering::Release);
    }

    pub fn chaos(&self) -> ChaosMode {
        ChaosMode::from_u8(self.chaos.load(Ordering::Acquire))
    }

    pub fn key_rejected(&self) -> bool {
        self.key_rejected.load(Ordering::Acquire)
    }

    pub fn breaker_open(&self) -> bool {
        self.breaker.is_open()
    }

    pub fn notice(&self) -> Option<&'static str> {
        if !self.configured {
            Some(NOTICE_NOT_CONFIGURED)
        } else if self.key_rejected() {
            Some(NOTICE_KEY_REJECTED)
        } else if self.breaker_open() {
            Some(NOTICE_BREAKER_OPEN)
        } else {
            None
        }
    }
}

/// The decorator stack as `Arc<dyn Llm>`, plus the shared chaos and breaker state.
#[derive(Clone)]
pub struct LlmStack {
    llm: Arc<dyn Llm>,
    shared: LlmShared,
}

impl LlmStack {
    /// Builds the stack from configuration.
    ///
    /// A missing key does not build an HTTP client and does not panic.
    /// Calls then fail with `LlmError::NotConfigured`.
    pub fn from_config(config: &Config) -> Result<Self, LlmError> {
        let shared = LlmShared::new(&config.llm, config.llm.is_configured());
        if !config.llm.is_configured() {
            return Ok(Self {
                llm: Arc::new(NotConfigured),
                shared,
            });
        }
        let provider = OpenAiCompat::new(&config.llm)?;
        Ok(Self::assemble(config, provider, shared))
    }

    /// Wraps a provider that already exists. Tests use this with a scripted model.
    /// The no-key path is `from_config`: this always treats the stack as configured.
    pub fn with_provider<L>(config: &Config, provider: L) -> Self
    where
        L: Llm + 'static,
    {
        let shared = LlmShared::new(&config.llm, true);
        Self::assemble(config, provider, shared)
    }

    fn assemble<L>(config: &Config, provider: L, shared: LlmShared) -> Self
    where
        L: Llm + 'static,
    {
        // Outermost first at the call site: gate, breaker, retry, timeout, chaos.
        // Chaos wraps the provider so the outer layers see injected faults as real ones.
        // The breaker wraps retry, so one action counts as one failure.
        let chaos = Chaos::new(provider, Arc::clone(&shared.chaos));
        let timed = Timeout::new(chaos, config.llm.timeout);
        let retry = Retry::new(timed, config.llm.retries);
        let breaker = Breaker::new(retry, Arc::clone(&shared.breaker));
        let gate = KeyGate::new(breaker, Arc::clone(&shared.key_rejected));
        Self {
            llm: Arc::new(gate),
            shared,
        }
    }

    pub fn llm(&self) -> &dyn Llm {
        self.llm.as_ref()
    }

    pub fn set_chaos(&self, mode: ChaosMode) {
        self.shared.set_chaos(mode);
    }

    pub fn chaos(&self) -> ChaosMode {
        self.shared.chaos()
    }

    pub fn notice(&self) -> Option<&'static str> {
        self.shared.notice()
    }

    pub fn breaker_open(&self) -> bool {
        self.shared.breaker_open()
    }

    pub fn key_rejected(&self) -> bool {
        self.shared.key_rejected()
    }
}

struct NotConfigured;

#[async_trait]
impl Llm for NotConfigured {
    async fn complete(&self, _request: LlmRequest) -> Result<LlmResponse, LlmError> {
        Err(LlmError::NotConfigured)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{
        ChaosMode, Config, LLM_API_KEY, LLM_BREAKER_COOLDOWN_S, LLM_BREAKER_THRESHOLD, LLM_CHAOS,
        LLM_RETRIES,
    };
    use crate::llm::{
        LlmError, LlmRequest, LlmResponse, ScriptedLlm, NOTICE_KEY_REJECTED, NOTICE_NOT_CONFIGURED,
    };

    fn config_with(pairs: &[(&str, &str)]) -> Config {
        Config::from_lookup(|name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_owned())
        })
        .unwrap()
    }

    #[tokio::test]
    async fn missing_or_blank_key_builds_no_client() {
        for pairs in [Vec::new(), vec![(LLM_API_KEY, "   ")]] {
            let config = config_with(&pairs);
            let stack = LlmStack::from_config(&config).unwrap();
            assert_eq!(stack.notice(), Some(NOTICE_NOT_CONFIGURED));
            let err = stack
                .llm()
                .complete(LlmRequest::new("system", "user"))
                .await
                .unwrap_err();
            assert_eq!(err, LlmError::NotConfigured);
            assert_eq!(err.to_string(), "LLM is not configured");
        }
    }

    #[tokio::test]
    async fn configured_stack_builds_without_calling_the_network() {
        let config = config_with(&[(LLM_API_KEY, "test-key")]);
        let stack = LlmStack::from_config(&config).unwrap();
        assert_eq!(stack.notice(), None);
        assert!(!stack.key_rejected());
    }

    #[tokio::test]
    async fn set_chaos_resets_the_breaker_and_a_rejected_key() {
        let script = ScriptedLlm::always(Err(LlmError::Unreachable));
        let config = config_with(&[
            (LLM_API_KEY, "test-key"),
            (LLM_RETRIES, "0"),
            (LLM_BREAKER_THRESHOLD, "2"),
            (LLM_BREAKER_COOLDOWN_S, "60"),
        ]);
        let stack = LlmStack::with_provider(&config, script.clone());
        let request = LlmRequest::new("system", "user");
        assert!(stack.llm().complete(request.clone()).await.is_err());
        assert!(stack.llm().complete(request.clone()).await.is_err());
        assert!(stack.breaker_open());
        assert_eq!(script.calls(), 2);

        stack.set_chaos(ChaosMode::Ok);
        assert!(!stack.breaker_open());
        assert!(stack.llm().complete(request.clone()).await.is_err());
        assert_eq!(script.calls(), 3);
        assert!(!stack.breaker_open());

        let rejected = ScriptedLlm::always(Err(LlmError::KeyRejected));
        let stack = LlmStack::with_provider(&config, rejected.clone());
        assert_eq!(
            stack.llm().complete(request.clone()).await.unwrap_err(),
            LlmError::KeyRejected
        );
        assert!(stack.key_rejected());
        assert_eq!(
            stack.llm().complete(request.clone()).await.unwrap_err(),
            LlmError::KeyRejected
        );
        assert_eq!(rejected.calls(), 1);

        stack.set_chaos(ChaosMode::Error);
        assert!(!stack.key_rejected());
        assert_eq!(stack.chaos(), ChaosMode::Error);
        let err = stack.llm().complete(request.clone()).await.unwrap_err();
        assert_eq!(err, LlmError::Unavailable { status: 503 });
        assert_eq!(rejected.calls(), 1);
        assert!(!format!("{err} {err:?}").contains("test-key"));

        let quiet = ScriptedLlm::always(Ok(LlmResponse::new("from-provider")));
        let chaos = config_with(&[
            (LLM_API_KEY, "test-key"),
            (LLM_RETRIES, "0"),
            (LLM_CHAOS, "unauthorized"),
        ]);
        let stack = LlmStack::with_provider(&chaos, quiet.clone());
        assert_eq!(
            stack.llm().complete(request.clone()).await.unwrap_err(),
            LlmError::KeyRejected
        );
        assert!(stack.key_rejected());
        assert_eq!(quiet.calls(), 0);
        assert_eq!(
            stack.llm().complete(request).await.unwrap_err(),
            LlmError::KeyRejected
        );
        assert_eq!(quiet.calls(), 0);
        assert_eq!(stack.notice(), Some(NOTICE_KEY_REJECTED));
    }
}
