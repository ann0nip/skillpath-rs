#![warn(clippy::unwrap_used, clippy::expect_used)]

use anyhow::Context;
use learning_path_service::config::{Config, Seed, LLM_API_KEY};
use learning_path_service::domain::{Catalog, SystemClock};
use learning_path_service::llm::LlmStack;
use learning_path_service::web::{router, AppState, Store};
use std::path::PathBuf;
use std::sync::Arc;

const ADDR: &str = "127.0.0.1:3000";

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt::init();

    let config = Config::from_env().context("invalid configuration")?;
    if config.llm.is_configured() {
        tracing::info!(model = %config.llm.model, "LLM configured");
    } else {
        tracing::warn!("LLM not configured ({LLM_API_KEY} is not set), running on rules");
    }

    let catalog = Catalog::from_embedded().context("the skill catalog is invalid")?;
    tracing::info!(
        skills = catalog.skill_count(),
        goals = catalog.goals().len(),
        "validated the skill catalog"
    );
    let catalog = Arc::new(catalog);
    let clock = Arc::new(SystemClock);
    let store = Store::open(PathBuf::from("var")).context("could not open stored state")?;

    // Bind first. A busy port must not replace the saved profile.
    let listener = tokio::net::TcpListener::bind(ADDR)
        .await
        .with_context(|| format!("failed to bind to {ADDR}"))?;
    if config.seed == Seed::Demo {
        store
            .seed_demo(catalog.as_ref(), config.block_minutes, clock.as_ref())
            .context("could not seed the demo")?;
        tracing::info!("seeded the demo profile and an initial plan");
    }

    let llm = LlmStack::from_config(&config).context("could not prepare the LLM")?;
    let app = router(AppState::new(config, catalog, clock, store, llm));

    tracing::info!("Server listening on {ADDR}");
    axum::serve(listener, app).await.context("server failed")?;
    Ok(())
}
