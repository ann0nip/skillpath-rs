use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use async_trait::async_trait;

use super::error::LlmError;
use super::types::{Llm, LlmRequest, LlmResponse};

/// Test double. `always` repeats one step. `steps` returns each step once,
/// then [`LlmError::BadStatus`] with status 0.
#[derive(Clone)]
pub struct ScriptedLlm {
    inner: Arc<ScriptInner>,
}

struct ScriptInner {
    steps: Mutex<ScriptQueue>,
    calls: AtomicUsize,
    requests: Mutex<Vec<LlmRequest>>,
}

struct ScriptQueue {
    items: VecDeque<Result<LlmResponse, LlmError>>,
    repeat: bool,
}

impl ScriptedLlm {
    pub fn always(step: Result<LlmResponse, LlmError>) -> Self {
        Self::from_queue(vec![step], true)
    }

    pub fn steps(steps: Vec<Result<LlmResponse, LlmError>>) -> Self {
        Self::from_queue(steps, false)
    }

    pub fn calls(&self) -> usize {
        self.inner.calls.load(Ordering::SeqCst)
    }

    pub fn requests(&self) -> Vec<LlmRequest> {
        lock(&self.inner.requests).clone()
    }

    fn from_queue(steps: Vec<Result<LlmResponse, LlmError>>, repeat: bool) -> Self {
        Self {
            inner: Arc::new(ScriptInner {
                steps: Mutex::new(ScriptQueue {
                    items: VecDeque::from(steps),
                    repeat,
                }),
                calls: AtomicUsize::new(0),
                requests: Mutex::new(Vec::new()),
            }),
        }
    }

    fn next_step(&self) -> Result<LlmResponse, LlmError> {
        let mut queue = lock(&self.inner.steps);
        if queue.repeat {
            return queue.items.front().cloned().unwrap_or_else(exhausted);
        }
        queue.items.pop_front().unwrap_or_else(exhausted)
    }
}

fn exhausted() -> Result<LlmResponse, LlmError> {
    Err(LlmError::BadStatus { status: 0 })
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[async_trait]
impl Llm for ScriptedLlm {
    async fn complete(&self, request: LlmRequest) -> Result<LlmResponse, LlmError> {
        self.inner.calls.fetch_add(1, Ordering::SeqCst);
        lock(&self.inner.requests).push(request);
        self.next_step()
    }
}
