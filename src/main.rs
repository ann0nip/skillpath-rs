#![warn(clippy::unwrap_used, clippy::expect_used)]

use anyhow::Context;
use axum::{routing::get, Json, Router};
use learning_path_service::config::{Config, LLM_API_KEY};
use learning_path_service::domain::Catalog;
use serde_json::{json, Value};
use std::sync::Arc;

const ADDR: &str = "0.0.0.0:3000";

#[derive(Clone)]
struct AppState {
    #[allow(dead_code)] // The UI reads the catalog when the pages land.
    catalog: Arc<Catalog>,
}

async fn health() -> Json<Value> {
    Json(json!({
        "status": "healthy",
        "service": "learning_path_service"
    }))
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt::init();

    let config = Config::from_env().context("invalid configuration")?;
    if config.llm.is_configured() {
        tracing::info!(model = %config.llm.model, "LLM configured");
    } else {
        tracing::warn!("LLM not configured ({LLM_API_KEY} is not set), running on rules");
    }

    // Embedded skills, metadata, and goals. A bad catalog stops startup
    // with a message that names the rule, not a file path.
    let catalog = Catalog::from_embedded().context("the skill catalog is invalid")?;
    tracing::info!(
        skills = catalog.skill_count(),
        goals = catalog.goals().len(),
        "validated the skill catalog"
    );

    let state = AppState {
        catalog: Arc::new(catalog),
    };

    let app = Router::new()
        .route("/health", get(health))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind(ADDR)
        .await
        .with_context(|| format!("failed to bind to {ADDR}"))?;

    tracing::info!("Server listening on {}", ADDR);

    axum::serve(listener, app).await.context("server failed")?;
    Ok(())
}
