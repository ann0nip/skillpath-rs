use crate::domain::{
    AddSkillToGapRequest, CreateProfileRequest, GapAnalysis, LearningPath, Profile,
    UpdateProfileRequest,
};
use crate::error::Error;
use crate::gap_analysis;
use crate::learning_path;
use crate::skill_graph::SkillGraph;
use crate::storage::Storage;
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
    Json, Router,
};
use serde::Deserialize;
use std::sync::Arc;

pub struct AppState {
    pub storage: Storage,
    pub skill_graph: SkillGraph,
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            Error::SkillNotFound(_) => (StatusCode::NOT_FOUND, self.to_string()),
            Error::ProfileNotFound(_) => (StatusCode::NOT_FOUND, self.to_string()),
            Error::InvalidSkillGraph(_) => (StatusCode::BAD_REQUEST, self.to_string()),
            Error::StorageError(_) => (StatusCode::INTERNAL_SERVER_ERROR, self.to_string()),
            Error::IoError(_) => (StatusCode::INTERNAL_SERVER_ERROR, self.to_string()),
            Error::JsonError(_) => (StatusCode::BAD_REQUEST, self.to_string()),
        };

        (status, Json(serde_json::json!({"error": message}))).into_response()
    }
}

pub fn app(state: AppState) -> Router {
    let shared_state = Arc::new(state);

    Router::new()
        .route("/profiles", post(create_profile))
        .route("/profiles/:id", get(get_profile))
        .route("/profiles/:id", put(update_profile))
        .route("/profiles/:id/gap", get(get_gap_analysis))
        .route("/profiles/:id/gap/analyze", post(analyze_gap))
        .route("/profiles/:id/gap/skills", post(add_skill_to_gap))
        .route(
            "/profiles/:id/gap/skills/:skill_id",
            delete(remove_skill_from_gap),
        )
        .route("/profiles/:id/learning-path", get(get_learning_path))
        .route(
            "/profiles/:id/learning-path/generate",
            post(generate_learning_path),
        )
        .route("/health", get(health_check))
        .with_state(shared_state)
}

async fn health_check() -> impl IntoResponse {
    Json(serde_json::json!({"status": "ok"}))
}

async fn create_profile(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CreateProfileRequest>,
) -> Result<Json<Profile>, Error> {
    let profile = Profile::new(req.name, req.current_skills, req.goal);
    let saved = state.storage.create_profile(profile)?;
    Ok(Json(saved))
}

async fn get_profile(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<Profile>, Error> {
    let profile = state.storage.get_profile(&id)?;
    Ok(Json(profile))
}

async fn update_profile(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<UpdateProfileRequest>,
) -> Result<Json<Profile>, Error> {
    let mut profile = state.storage.get_profile(&id)?;

    if let Some(name) = req.name {
        profile.name = name;
    }
    if let Some(skills) = req.current_skills {
        profile.current_skills = skills;
    }
    if let Some(goal) = req.goal {
        profile.goal = goal;
    }

    let updated = state.storage.update_profile(&id, profile)?;
    Ok(Json(updated))
}

#[derive(Debug, Deserialize)]
struct AnalyzeGapRequest {
    target_skills: Vec<u32>,
}

async fn analyze_gap(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<AnalyzeGapRequest>,
) -> Result<Json<GapAnalysis>, Error> {
    let profile = state.storage.get_profile(&id)?;
    let gap = gap_analysis::analyze_gap(&profile, &state.skill_graph, &req.target_skills)?;
    let saved = state.storage.save_gap_analysis(gap)?;
    Ok(Json(saved))
}

async fn get_gap_analysis(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<GapAnalysis>, Error> {
    let gap = state.storage.get_gap_analysis(&id)?;
    Ok(Json(gap))
}

async fn add_skill_to_gap(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<AddSkillToGapRequest>,
) -> Result<Json<GapAnalysis>, Error> {
    let mut gap = state.storage.get_gap_analysis(&id)?;
    let skill = state.skill_graph.get_skill(req.skill_id)?;

    gap_analysis::add_skill_to_gap(
        &mut gap,
        req.skill_id,
        skill.name.clone(),
        req.reason,
        &state.skill_graph,
    )?;

    let saved = state.storage.save_gap_analysis(gap)?;
    Ok(Json(saved))
}

async fn remove_skill_from_gap(
    State(state): State<Arc<AppState>>,
    Path((id, skill_id)): Path<(String, u32)>,
) -> Result<Json<GapAnalysis>, Error> {
    let mut gap = state.storage.get_gap_analysis(&id)?;
    gap_analysis::remove_skill_from_gap(&mut gap, skill_id);
    let saved = state.storage.save_gap_analysis(gap)?;
    Ok(Json(saved))
}

async fn generate_learning_path(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<LearningPath>, Error> {
    let gap = state.storage.get_gap_analysis(&id)?;
    let path = learning_path::generate_learning_path(&gap, &state.skill_graph)?;
    let saved = state.storage.save_learning_path(path)?;
    Ok(Json(saved))
}

async fn get_learning_path(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<LearningPath>, Error> {
    let path = state.storage.get_learning_path(&id)?;
    Ok(Json(path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{Skill, SkillLevel, UserSkill};
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    fn test_app() -> Router {
        let skill_graph = SkillGraph::from_skills(vec![
            Skill {
                id: 1,
                name: "Programming".to_string(),
                parent_id: None,
            },
            Skill {
                id: 2,
                name: "JavaScript".to_string(),
                parent_id: Some(1),
            },
            Skill {
                id: 3,
                name: "TypeScript".to_string(),
                parent_id: Some(2),
            },
        ])
        .unwrap();

        let storage = Storage::new("/tmp/test_storage").unwrap();

        app(AppState {
            storage,
            skill_graph,
        })
    }

    #[tokio::test]
    async fn test_health_check() {
        let app = test_app();

        let response = app
            .oneshot(
                Request::builder()
                    .uri("/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_create_and_get_profile() {
        let app = test_app();

        let create_req = CreateProfileRequest {
            name: "Test User".to_string(),
            current_skills: vec![UserSkill {
                skill_id: 1,
                level: SkillLevel::Beginner,
                experience_months: Some(6),
            }],
            goal: "Learn TypeScript".to_string(),
        };

        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/profiles")
                    .header("content-type", "application/json")
                    .body(Body::from(serde_json::to_string(&create_req).unwrap()))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
    }
}
