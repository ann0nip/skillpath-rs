use axum::{routing::get, Json, Router};
use learning_path_service::SkillGraph;
use serde_json::{json, Value};
use std::sync::Arc;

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
async fn main() {
    tracing_subscriber::fmt::init();

    // Load and validate skills.json at startup
    let skill_graph =
        SkillGraph::load_from_file("skills.json").expect("Failed to load skills.json");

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

    let addr = "0.0.0.0:3000";
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("Failed to bind to address");

    tracing::info!("Server listening on {}", addr);

    axum::serve(listener, app).await.expect("Server failed");
}
