//! The status line above every page.
//!
//! Step D maps the advisor's notice constants onto [`Status`]. The wording
//! lives with the advisor, not in the templates.

use crate::llm::{LlmStack, NOTICE_BREAKER_OPEN, NOTICE_KEY_REJECTED, NOTICE_NOT_CONFIGURED};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    LlmNotConfigured,
    KeyRejected,
    BreakerOpen,
}

impl Status {
    pub fn text(self) -> &'static str {
        match self {
            Self::LlmNotConfigured => NOTICE_NOT_CONFIGURED,
            Self::KeyRejected => NOTICE_KEY_REJECTED,
            Self::BreakerOpen => NOTICE_BREAKER_OPEN,
        }
    }

    /// The banner follows the stack. Wording stays in the advisor constants.
    pub fn from_stack(stack: &LlmStack) -> Option<Self> {
        match stack.notice() {
            Some(NOTICE_NOT_CONFIGURED) => Some(Self::LlmNotConfigured),
            Some(NOTICE_KEY_REJECTED) => Some(Self::KeyRejected),
            Some(NOTICE_BREAKER_OPEN) => Some(Self::BreakerOpen),
            _ => None,
        }
    }
}

pub const STALE_NOTICE: &str = "This page was out of date, so nothing was changed.";
