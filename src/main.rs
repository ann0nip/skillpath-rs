#![warn(clippy::unwrap_used, clippy::expect_used)]

use anyhow::Context;
use axum::{routing::get, Json, Router};
use learning_path_service::config::{Config, LLM_API_KEY};
use learning_path_service::SkillGraph;
use serde_json::{json, Value};
use std::sync::Arc;

const ADDR: &str = "0.0.0.0:3000";

#[derive(Clone)]
struct AppState {
    #[allow(dead_code)] // Will be used in future batches for domain operations
    skill_graph: Arc<SkillGraph>,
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

    // Load and validate skills.json at startup
    let skill_graph =
        SkillGraph::load_from_file("skills.json").context("failed to load skills.json")?;

    tracing::info!(
        "Loaded {} skills from skills.json",
        skill_graph.all_skills().len()
    );

    let state = AppState {
        skill_graph: Arc::new(skill_graph),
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
