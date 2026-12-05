//! Rules-only pages for the profile, the gap, the path, and today.

mod actions;
mod banner;
mod error;
mod handlers;
mod store;
mod view;

use std::sync::Arc;

pub use error::AppError;
pub use store::Store;

use crate::config::Config;
use crate::domain::{Catalog, Clock};

#[derive(Clone)]
pub struct AppState {
    pub config: Config,
    pub catalog: Arc<Catalog>,
    pub clock: Arc<dyn Clock>,
    pub store: Store,
}

pub fn router(state: AppState) -> axum::Router {
    handlers::router(state)
}
