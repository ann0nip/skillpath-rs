//! Rules-only pages for the profile, the gap, the path, and today.

mod actions;
mod agent;
mod banner;
mod error;
mod handlers;
mod store;
mod view;

use std::sync::{Arc, Mutex};

pub use error::AppError;
pub use store::Store;

use crate::config::Config;
use crate::domain::{Catalog, Clock};
use crate::llm::LlmStack;

#[derive(Clone)]
pub struct AppState {
    pub config: Config,
    pub catalog: Arc<Catalog>,
    pub clock: Arc<dyn Clock>,
    pub store: Store,
    pub llm: LlmStack,
    proposal: Arc<Mutex<Option<agent::Proposal>>>,
}

impl AppState {
    pub fn new(
        config: Config,
        catalog: Arc<Catalog>,
        clock: Arc<dyn Clock>,
        store: Store,
        llm: LlmStack,
    ) -> Self {
        Self {
            config,
            catalog,
            clock,
            store,
            llm,
            proposal: Arc::new(Mutex::new(None)),
        }
    }

    pub(super) fn stored_proposal(&self) -> Result<Option<agent::Proposal>, AppError> {
        self.proposal
            .lock()
            .map(|guard| guard.clone())
            .map_err(|_| AppError::LockPoisoned)
    }

    pub(super) fn store_proposal(&self, proposal: Option<agent::Proposal>) -> Result<(), AppError> {
        let mut guard = self.proposal.lock().map_err(|_| AppError::LockPoisoned)?;
        *guard = proposal;
        Ok(())
    }
}

pub fn router(state: AppState) -> axum::Router {
    handlers::router(state)
}
