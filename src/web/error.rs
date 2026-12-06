//! One error type for the pages. Plan problems are 422. Storage and
//! template failures are 500 with a fixed message, never a path.

use crate::domain::PlanError;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error(transparent)]
    Plan(#[from] PlanError),

    #[error("unknown skill")]
    UnknownSkill,

    #[error("unknown goal")]
    UnknownGoal,

    #[error("{0}")]
    Form(&'static str),

    #[error("stored state is not usable")]
    Store,

    #[error("the saved profile goal does not match the latest revision")]
    GoalMismatch,

    #[error("the page could not be rendered")]
    Render,

    #[error("stored state is locked")]
    LockPoisoned,
}

impl AppError {
    pub fn status(&self) -> StatusCode {
        match self {
            Self::Plan(_) | Self::UnknownSkill | Self::UnknownGoal | Self::Form(_) => {
                StatusCode::UNPROCESSABLE_ENTITY
            }
            Self::Store | Self::GoalMismatch | Self::Render | Self::LockPoisoned => {
                StatusCode::INTERNAL_SERVER_ERROR
            }
        }
    }

    /// The text a response may show. Server failures stay generic.
    pub fn client_message(&self) -> String {
        match self {
            Self::Plan(err) => err.to_string(),
            Self::UnknownSkill => "Unknown skill.".to_owned(),
            Self::UnknownGoal => "Unknown goal.".to_owned(),
            Self::Form(message) => (*message).to_owned(),
            Self::Store | Self::GoalMismatch | Self::Render | Self::LockPoisoned => {
                "Something went wrong.".to_owned()
            }
        }
    }

    fn server_kind(&self) -> &'static str {
        match self {
            Self::Store => "store",
            Self::GoalMismatch => "goal_mismatch",
            Self::Render => "template",
            Self::LockPoisoned => "poisoned",
            Self::Plan(_) | Self::UnknownSkill | Self::UnknownGoal | Self::Form(_) => "client",
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let status = self.status();
        if status.is_server_error() {
            tracing::error!(kind = self.server_kind(), "request failed");
        }
        (status, self.client_message()).into_response()
    }
}
