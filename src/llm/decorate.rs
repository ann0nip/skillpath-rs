use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use async_trait::async_trait;

use crate::config::ChaosMode;

use super::error::LlmError;
use super::types::{Llm, LlmRequest, LlmResponse};

/// Reply used when chaos mode is `garbage`.
pub const CHAOS_GARBAGE: &str = "not json";
/// Reply used when chaos mode is `bad_ids`. Valid coach JSON with one unknown skill id.
pub const CHAOS_BAD_IDS: &str = "{\"adjustments\":[{\"skill_id\":999999,\"action\":\"review\",\"because_skill_id\":26,\"reason\":\"chaos\"}]}";

const SLOW_DELAY: Duration = Duration::from_secs(60);

/// Cancels the inner call when the attempt runs longer than `limit`.
pub struct Timeout<L> {
    inner: L,
    limit: Duration,
}

impl<L> Timeout<L> {
    pub fn new(inner: L, limit: Duration) -> Self {
        Self { inner, limit }
    }
}

#[async_trait]
impl<L: Llm> Llm for Timeout<L> {
    async fn complete(&self, request: LlmRequest) -> Result<LlmResponse, LlmError> {
        match tokio::time::timeout(self.limit, self.inner.complete(request)).await {
            Ok(result) => result,
            Err(_elapsed) => Err(LlmError::Timeout),
        }
    }
}

/// Retries a timeout, HTTP 429 or HTTP 5xx. `retries` is the number of extra attempts.
pub struct Retry<L> {
    inner: L,
    retries: u32,
}

impl<L> Retry<L> {
    pub fn new(inner: L, retries: u32) -> Self {
        Self { inner, retries }
    }
}

#[async_trait]
impl<L: Llm> Llm for Retry<L> {
    async fn complete(&self, request: LlmRequest) -> Result<LlmResponse, LlmError> {
        let mut left = self.retries;
        let mut attempt = 0u32;
        loop {
            match self.inner.complete(request.clone()).await {
                Ok(response) => return Ok(response),
                Err(err) if err.is_retryable() && left > 0 => {
                    left -= 1;
                    attempt += 1;
                    tokio::time::sleep(backoff(attempt)).await;
                }
                Err(err) => return Err(err),
            }
        }
    }
}

/// Jittered delay before retry number `retry_number` (1-based). One retry is the
/// default, so the window stays under a second and the tests stay quick.
fn backoff(retry_number: u32) -> Duration {
    let shift = retry_number.saturating_sub(1).min(3);
    let base_ms = 100u64 << shift;
    let jitter_ms = fastrand::u64(0..=base_ms);
    Duration::from_millis(base_ms + jitter_ms)
}

/// Opens after `threshold` consecutive transport failures. One allowed call is
/// one failure, because this layer sits outside retry.
pub struct Breaker<L> {
    inner: L,
    state: Arc<BreakerState>,
}

impl<L> Breaker<L> {
    pub(crate) fn new(inner: L, state: Arc<BreakerState>) -> Self {
        Self { inner, state }
    }
}

#[async_trait]
impl<L: Llm> Llm for Breaker<L> {
    async fn complete(&self, request: LlmRequest) -> Result<LlmResponse, LlmError> {
        let trial = self.state.before_call()?;
        let mut flight = Flight {
            state: Arc::clone(&self.state),
            open: true,
            trial,
        };
        let result = self.inner.complete(request).await;
        flight.disarm();
        self.state.record(&result);
        result
    }
}

struct Flight {
    state: Arc<BreakerState>,
    open: bool,
    /// Only the half-open trial may release the slot if it is cancelled.
    trial: bool,
}

impl Flight {
    fn disarm(&mut self) {
        self.open = false;
    }
}

impl Drop for Flight {
    fn drop(&mut self) {
        if self.open && self.trial {
            // A cancelled half-open trial must not stick and reject every later call.
            self.state.abandon();
        }
    }
}

pub(crate) struct BreakerState {
    threshold: u32,
    cooldown: Duration,
    phase: Mutex<Phase>,
}

enum Phase {
    Closed { consecutive: u32 },
    Open { until: Instant },
    HalfOpen,
}

impl BreakerState {
    pub(crate) fn new(threshold: u32, cooldown: Duration) -> Self {
        Self {
            threshold: threshold.max(1),
            cooldown,
            phase: Mutex::new(Phase::Closed { consecutive: 0 }),
        }
    }

    pub(crate) fn reset(&self) {
        *lock(&self.phase) = Phase::Closed { consecutive: 0 };
    }

    pub(crate) fn is_open(&self) -> bool {
        match *lock(&self.phase) {
            Phase::Open { until } => Instant::now() < until,
            Phase::HalfOpen | Phase::Closed { .. } => false,
        }
    }

    /// `Ok(true)` is the half-open trial. `Ok(false)` is an ordinary closed call.
    fn before_call(&self) -> Result<bool, LlmError> {
        let mut phase = lock(&self.phase);
        match *phase {
            Phase::Open { until } if Instant::now() < until => Err(LlmError::BreakerOpen),
            Phase::Open { .. } => {
                *phase = Phase::HalfOpen;
                Ok(true)
            }
            Phase::HalfOpen => Err(LlmError::BreakerOpen),
            Phase::Closed { .. } => Ok(false),
        }
    }

    fn record(&self, result: &Result<LlmResponse, LlmError>) {
        let mut phase = lock(&self.phase);
        match result {
            Ok(_) => *phase = Phase::Closed { consecutive: 0 },
            Err(err) if err.is_transport() => {
                let consecutive = match *phase {
                    Phase::Closed { consecutive } => consecutive.saturating_add(1),
                    Phase::HalfOpen | Phase::Open { .. } => self.threshold,
                };
                if consecutive >= self.threshold {
                    *phase = Phase::Open {
                        until: self.open_deadline(),
                    };
                } else {
                    *phase = Phase::Closed { consecutive };
                }
            }
            // Only a 429 keeps a closed streak (5xx, 429, 5xx is two failures).
            // Any other non-transport error, including 400, 404, a 2xx with no
            // completion, and a rejected key, clears it. A half-open trial that is not
            // a transport failure reached the provider, so the breaker closes.
            Err(err) => {
                let keep_closed_streak = matches!(err, LlmError::Unavailable { status: 429 })
                    && matches!(*phase, Phase::Closed { .. });
                if !keep_closed_streak {
                    *phase = Phase::Closed { consecutive: 0 };
                }
            }
        }
    }

    fn abandon(&self) {
        let mut phase = lock(&self.phase);
        if matches!(*phase, Phase::HalfOpen) {
            // The trial was cancelled, not judged. A deadline already in the
            // past lets the next call try again. Leaving HalfOpen would reject
            // every later call.
            let until = Instant::now()
                .checked_sub(Duration::from_millis(1))
                .unwrap_or_else(Instant::now);
            *phase = Phase::Open { until };
        }
    }

    fn open_deadline(&self) -> Instant {
        Instant::now()
            .checked_add(self.cooldown)
            .unwrap_or_else(Instant::now)
    }

    #[cfg(test)]
    pub(crate) fn cooldown_elapsed_for_test(&self) {
        let mut phase = lock(&self.phase);
        if let Phase::Open { .. } = *phase {
            let until = Instant::now()
                .checked_sub(Duration::from_millis(1))
                .unwrap_or_else(Instant::now);
            *phase = Phase::Open { until };
        }
    }
}

/// Shared chaos mode. Failure modes do not call the provider. `slow` waits
/// long enough that the timeout layer cancels it.
pub struct Chaos<L> {
    inner: L,
    mode: Arc<AtomicU8>,
}

impl<L> Chaos<L> {
    pub fn new(inner: L, mode: Arc<AtomicU8>) -> Self {
        Self { inner, mode }
    }
}

#[async_trait]
impl<L: Llm> Llm for Chaos<L> {
    async fn complete(&self, request: LlmRequest) -> Result<LlmResponse, LlmError> {
        match ChaosMode::from_u8(self.mode.load(Ordering::Acquire)) {
            ChaosMode::Ok => self.inner.complete(request).await,
            ChaosMode::Timeout => Err(LlmError::Timeout),
            ChaosMode::Error => Err(LlmError::Unavailable { status: 503 }),
            ChaosMode::Garbage => Ok(LlmResponse::new(CHAOS_GARBAGE)),
            ChaosMode::BadIds => Ok(LlmResponse::new(CHAOS_BAD_IDS)),
            ChaosMode::Slow => {
                tokio::time::sleep(SLOW_DELAY).await;
                self.inner.complete(request).await
            }
            ChaosMode::Unauthorized => Err(LlmError::KeyRejected),
        }
    }
}

/// After HTTP 401 or 403, or an HTTP 400 whose body names an API key, later
/// calls stop until chaos is set again or the process restarts. The provider
/// is not called again.
pub struct KeyGate<L> {
    inner: L,
    rejected: Arc<AtomicBool>,
}

impl<L> KeyGate<L> {
    pub fn new(inner: L, rejected: Arc<AtomicBool>) -> Self {
        Self { inner, rejected }
    }
}

#[async_trait]
impl<L: Llm> Llm for KeyGate<L> {
    async fn complete(&self, request: LlmRequest) -> Result<LlmResponse, LlmError> {
        if self.rejected.load(Ordering::Acquire) {
            return Err(LlmError::KeyRejected);
        }
        match self.inner.complete(request).await {
            Err(LlmError::KeyRejected) => {
                self.rejected.store(true, Ordering::Release);
                Err(LlmError::KeyRejected)
            }
            other => other,
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ChaosMode;
    use crate::llm::{Llm, LlmError, LlmRequest, LlmResponse, ScriptedLlm};
    use async_trait::async_trait;
    use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Duration;

    fn req() -> LlmRequest {
        LlmRequest::new("system", "user")
    }

    #[test]
    fn backoff_doubles_from_100_ms_adds_jitter_and_stops_at_800_ms() {
        for (retry_number, base_ms) in [(1, 100), (2, 200), (3, 400), (4, 800), (9, 800)] {
            for _ in 0..50 {
                let ms = backoff(retry_number).as_millis();
                assert!(
                    (base_ms..=2 * base_ms).contains(&ms),
                    "retry {retry_number}: {ms} ms"
                );
            }
        }
    }

    #[tokio::test]
    async fn retry_repeats_a_timeout_and_stops_for_a_rejected_key() {
        let timeouts = ScriptedLlm::steps(vec![Err(LlmError::Timeout), Ok(LlmResponse::new("ok"))]);
        let retry = Retry::new(timeouts.clone(), 1);
        let response = retry.complete(req()).await.unwrap();
        assert_eq!(response.content, "ok");
        assert_eq!(timeouts.calls(), 2);

        let rejected = ScriptedLlm::always(Err(LlmError::KeyRejected));
        let retry = Retry::new(rejected.clone(), 1);
        let err = retry.complete(req()).await.unwrap_err();
        assert_eq!(err, LlmError::KeyRejected);
        assert_eq!(rejected.calls(), 1);

        let down = ScriptedLlm::always(Err(LlmError::Unreachable));
        let retry = Retry::new(down.clone(), 1);
        let err = retry.complete(req()).await.unwrap_err();
        assert_eq!(err, LlmError::Unreachable);
        assert_eq!(down.calls(), 1);
    }

    #[tokio::test]
    async fn timeout_cancels_slow_chaos_without_calling_the_provider() {
        let script = ScriptedLlm::always(Ok(LlmResponse::new("late")));
        let mode = Arc::new(AtomicU8::new(ChaosMode::Slow.as_u8()));
        let chaos = Chaos::new(script.clone(), mode);
        let timed = Timeout::new(chaos, Duration::from_millis(40));
        let result = tokio::time::timeout(Duration::from_secs(1), timed.complete(req())).await;
        assert!(matches!(result, Ok(Err(LlmError::Timeout))));
        assert_eq!(script.calls(), 0);
    }

    #[tokio::test]
    async fn chaos_failure_modes_do_not_call_the_provider() {
        let script = ScriptedLlm::always(Ok(LlmResponse::new("from-provider")));
        let mode = Arc::new(AtomicU8::new(ChaosMode::Ok.as_u8()));
        let chaos = Chaos::new(script.clone(), Arc::clone(&mode));

        let ok = chaos.complete(req()).await.unwrap();
        assert_eq!(ok.content, "from-provider");
        assert_eq!(script.calls(), 1);

        mode.store(ChaosMode::Garbage.as_u8(), Ordering::Release);
        let garbage = chaos.complete(req()).await.unwrap();
        assert_eq!(garbage.content, CHAOS_GARBAGE);

        mode.store(ChaosMode::BadIds.as_u8(), Ordering::Release);
        let bad_ids = chaos.complete(req()).await.unwrap();
        assert_eq!(bad_ids.content, CHAOS_BAD_IDS);

        mode.store(ChaosMode::Error.as_u8(), Ordering::Release);
        let err = chaos.complete(req()).await.unwrap_err();
        assert_eq!(err, LlmError::Unavailable { status: 503 });

        mode.store(ChaosMode::Unauthorized.as_u8(), Ordering::Release);
        let err = chaos.complete(req()).await.unwrap_err();
        assert_eq!(err, LlmError::KeyRejected);
        assert!(!format!("{err} {err:?}").contains("from-provider"));
        assert_eq!(script.calls(), 1);
    }

    #[tokio::test]
    async fn breaker_opens_on_transport_failures_only_and_half_opens() {
        let script = ScriptedLlm::steps(vec![
            Err(LlmError::Unreachable),
            Ok(LlmResponse::new("recovered")),
            Err(LlmError::Unreachable),
            Err(LlmError::Timeout),
        ]);
        let state = Arc::new(BreakerState::new(2, Duration::from_secs(60)));
        let breaker = Breaker::new(script.clone(), Arc::clone(&state));

        assert!(breaker.complete(req()).await.is_err());
        assert!(!state.is_open());
        assert_eq!(breaker.complete(req()).await.unwrap().content, "recovered");
        assert!(breaker.complete(req()).await.is_err());
        assert!(!state.is_open());
        assert!(breaker.complete(req()).await.is_err());
        assert!(state.is_open());
        assert_eq!(script.calls(), 4);
        assert!(matches!(
            breaker.complete(req()).await,
            Err(LlmError::BreakerOpen)
        ));
        assert_eq!(script.calls(), 4);

        state.cooldown_elapsed_for_test();
        // The queued steps are spent, so the trial hits the exhausted script.
        let trial = breaker.complete(req()).await.unwrap_err();
        assert_eq!(trial, LlmError::BadStatus { status: 0 });
        assert!(!trial.is_transport());
        assert!(!state.is_open());
    }

    #[tokio::test]
    async fn failed_half_open_trial_opens_the_breaker_again() {
        let script = ScriptedLlm::always(Err(LlmError::Timeout));
        let state = Arc::new(BreakerState::new(1, Duration::from_secs(60)));
        let breaker = Breaker::new(script.clone(), Arc::clone(&state));
        assert!(breaker.complete(req()).await.is_err());
        assert!(state.is_open());
        state.cooldown_elapsed_for_test();
        assert!(breaker.complete(req()).await.is_err());
        assert!(state.is_open());
        assert!(matches!(
            breaker.complete(req()).await,
            Err(LlmError::BreakerOpen)
        ));
        assert_eq!(script.calls(), 2);
    }

    #[derive(Clone)]
    struct GateLlm {
        calls: Arc<AtomicUsize>,
        hang: Arc<AtomicBool>,
    }

    #[async_trait]
    impl Llm for GateLlm {
        async fn complete(&self, _request: LlmRequest) -> Result<LlmResponse, LlmError> {
            let n = self.calls.fetch_add(1, Ordering::SeqCst);
            if n == 0 {
                return Err(LlmError::Unreachable);
            }
            if self.hang.load(Ordering::SeqCst) {
                std::future::pending::<()>().await;
            }
            Ok(LlmResponse::new("trial"))
        }
    }

    #[tokio::test]
    async fn dropped_half_open_trial_can_be_tried_again() {
        let gate = GateLlm {
            calls: Arc::new(AtomicUsize::new(0)),
            hang: Arc::new(AtomicBool::new(true)),
        };
        let state = Arc::new(BreakerState::new(1, Duration::from_secs(60)));
        let breaker = Breaker::new(gate.clone(), Arc::clone(&state));
        assert!(matches!(
            breaker.complete(req()).await,
            Err(LlmError::Unreachable)
        ));
        assert!(state.is_open());
        state.cooldown_elapsed_for_test();

        let dropped =
            tokio::time::timeout(Duration::from_millis(50), breaker.complete(req())).await;
        assert!(dropped.is_err());
        assert_eq!(gate.calls.load(Ordering::SeqCst), 2);

        gate.hang.store(false, Ordering::SeqCst);
        let next = breaker.complete(req()).await.unwrap();
        assert_eq!(next.content, "trial");
        assert_eq!(gate.calls.load(Ordering::SeqCst), 3);
    }

    /// Hangs on calls 0 and 2. Call 1 fails. Later calls succeed.
    #[derive(Clone)]
    struct IndexedLlm {
        calls: Arc<AtomicUsize>,
    }

    #[async_trait]
    impl Llm for IndexedLlm {
        async fn complete(&self, _request: LlmRequest) -> Result<LlmResponse, LlmError> {
            match self.calls.fetch_add(1, Ordering::SeqCst) {
                0 | 2 => std::future::pending().await,
                1 => Err(LlmError::Unreachable),
                _ => Ok(LlmResponse::new("next")),
            }
        }
    }

    #[tokio::test]
    async fn cancelled_closed_call_does_not_free_the_trial_slot() {
        let calls = Arc::new(AtomicUsize::new(0));
        let state = Arc::new(BreakerState::new(1, Duration::from_secs(60)));
        let breaker = Breaker::new(
            IndexedLlm {
                calls: Arc::clone(&calls),
            },
            Arc::clone(&state),
        );

        let mut closed = Box::pin(breaker.complete(req()));
        tokio::select! {
            _ = closed.as_mut() => panic!("the closed call should hang"),
            _ = tokio::time::sleep(Duration::from_millis(30)) => {}
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        assert!(matches!(
            breaker.complete(req()).await,
            Err(LlmError::Unreachable)
        ));
        assert!(state.is_open());
        state.cooldown_elapsed_for_test();

        let mut trial = Box::pin(breaker.complete(req()));
        tokio::select! {
            _ = trial.as_mut() => panic!("the trial should hang"),
            _ = tokio::time::sleep(Duration::from_millis(30)) => {}
        }
        assert_eq!(calls.load(Ordering::SeqCst), 3);

        drop(closed);
        assert!(
            matches!(breaker.complete(req()).await, Err(LlmError::BreakerOpen)),
            "a cancelled closed call freed the trial slot"
        );
        assert_eq!(calls.load(Ordering::SeqCst), 3);

        drop(trial);
        let next = breaker.complete(req()).await.unwrap();
        assert_eq!(next.content, "next");
        assert_eq!(calls.load(Ordering::SeqCst), 4);
    }

    #[tokio::test]
    async fn http_429_leaves_the_transport_streak() {
        let script = ScriptedLlm::steps(vec![
            Err(LlmError::Unavailable { status: 500 }),
            Err(LlmError::Unavailable { status: 429 }),
            Err(LlmError::Unavailable { status: 500 }),
        ]);
        let state = Arc::new(BreakerState::new(2, Duration::from_secs(60)));
        let breaker = Breaker::new(script.clone(), Arc::clone(&state));
        assert!(breaker.complete(req()).await.is_err());
        assert!(!state.is_open());
        assert!(breaker.complete(req()).await.is_err());
        assert!(!state.is_open());
        assert!(breaker.complete(req()).await.is_err());
        assert!(state.is_open());
        assert_eq!(script.calls(), 3);
    }

    #[tokio::test]
    async fn a_non_429_error_resets_the_transport_streak() {
        for err in [
            LlmError::BadStatus { status: 400 },
            LlmError::BadStatus { status: 404 },
            LlmError::NoCompletion,
            LlmError::KeyRejected,
        ] {
            let script = ScriptedLlm::steps(vec![
                Err(LlmError::Unavailable { status: 500 }),
                Err(err.clone()),
                Err(LlmError::Unavailable { status: 500 }),
            ]);
            let state = Arc::new(BreakerState::new(2, Duration::from_secs(60)));
            let breaker = Breaker::new(script.clone(), Arc::clone(&state));
            assert!(breaker.complete(req()).await.is_err());
            assert!(breaker.complete(req()).await.is_err());
            assert!(breaker.complete(req()).await.is_err());
            assert!(!state.is_open(), "{err:?}");
            assert_eq!(script.calls(), 3, "{err:?}");
        }
    }

    #[tokio::test]
    async fn http_429_does_not_open_the_breaker() {
        let script = ScriptedLlm::always(Err(LlmError::Unavailable { status: 429 }));
        let state = Arc::new(BreakerState::new(2, Duration::from_secs(30)));
        let breaker = Breaker::new(script.clone(), Arc::clone(&state));
        assert!(breaker.complete(req()).await.is_err());
        assert!(breaker.complete(req()).await.is_err());
        let err = breaker.complete(req()).await.unwrap_err();
        assert_eq!(err, LlmError::Unavailable { status: 429 });
        assert!(!state.is_open());
        assert_eq!(script.calls(), 3);
    }
}
