use thiserror::Error;

/// Failures of one LLM call. The provider's response body is never stored here.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum LlmError {
    #[error("LLM request timed out")]
    Timeout,

    #[error("LLM key rejected")]
    KeyRejected,

    #[error("LLM provider unreachable")]
    Unreachable,

    /// HTTP 429 or 5xx. `status` is the code only.
    #[error("LLM provider unavailable ({status})")]
    Unavailable { status: u16 },

    /// Any other non-2xx HTTP status.
    #[error("LLM provider rejected the request ({status})")]
    BadStatus { status: u16 },

    /// A 2xx reply that is not a chat completion or has no message content.
    #[error("LLM reply has no completion")]
    NoCompletion,

    #[error("LLM breaker is open")]
    BreakerOpen,

    #[error("LLM is not configured")]
    NotConfigured,
}

impl LlmError {
    /// Timeout, HTTP 429 and HTTP 5xx. Connection failures and a rejected key are not.
    pub fn is_retryable(&self) -> bool {
        match self {
            Self::Timeout => true,
            Self::Unavailable { status } if *status == 429 || (500..600).contains(status) => true,
            Self::Unavailable { .. }
            | Self::KeyRejected
            | Self::Unreachable
            | Self::BadStatus { .. }
            | Self::NoCompletion
            | Self::BreakerOpen
            | Self::NotConfigured => false,
        }
    }

    /// Timeout, connection failure or HTTP 5xx. A 429 is retried and does not count.
    pub fn is_transport(&self) -> bool {
        match self {
            Self::Timeout | Self::Unreachable => true,
            Self::Unavailable { status } if (500..600).contains(status) => true,
            Self::Unavailable { .. }
            | Self::KeyRejected
            | Self::BadStatus { .. }
            | Self::NoCompletion
            | Self::BreakerOpen
            | Self::NotConfigured => false,
        }
    }
}
