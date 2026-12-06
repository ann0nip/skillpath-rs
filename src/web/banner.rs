//! The status line above every page.
//!
//! Step D maps the advisor's notice constants onto [`Status`]. The wording
//! lives with the advisor, not in the templates.

use crate::config::Config;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    LlmNotConfigured,
}

impl Status {
    pub const LLM_NOT_CONFIGURED: &'static str = crate::llm::NOTICE_NOT_CONFIGURED;

    pub fn text(self) -> &'static str {
        match self {
            Self::LlmNotConfigured => Self::LLM_NOT_CONFIGURED,
        }
    }

    pub fn from_config(config: &Config) -> Option<Self> {
        if config.llm.is_configured() {
            None
        } else {
            Some(Self::LlmNotConfigured)
        }
    }
}

pub const STALE_NOTICE: &str = "This page was out of date, so nothing was changed.";
