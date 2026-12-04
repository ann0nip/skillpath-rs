use learning_path_service::api::{app, AppState};
use learning_path_service::skill_graph::SkillGraph;
use learning_path_service::storage::Storage;
use std::env;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let host = env::var("HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
    let port = env::var("PORT").unwrap_or_else(|_| "3000".to_string());
    let data_dir = env::var("DATA_DIR").unwrap_or_else(|_| "./data".to_string());
    let skills_file = env::var("SKILLS_FILE").unwrap_or_else(|_| "./skills.json".to_string());

    println!("Loading skill graph from {}...", skills_file);
    let skill_graph = SkillGraph::load_from_file(&skills_file)?;
    println!("Loaded {} skills", skill_graph.get_all_skills().len());

    println!("Initializing storage in {}...", data_dir);
    let storage = Storage::new(&data_dir)?;

    let state = AppState {
        storage,
        skill_graph,
    };

    let app = app(state);
    let addr = format!("{}:{}", host, port);
    let listener = tokio::net::TcpListener::bind(&addr).await?;

    println!("🚀 Learning Path Service running on http://{}", addr);
    println!("   Health check: http://{}/health", addr);

    axum::serve(listener, app).await?;

    Ok(())
}
