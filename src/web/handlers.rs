//! Thin handlers: read the form, call one action, render.

use super::actions::{
    self, Apply, AvailabilityForm, GoalForm, ProfileForm, RemoveForm, RevisionForm, SkillForm,
};
use super::agent::{self, AgentApply, ChaosForm};
use super::banner::STALE_NOTICE;
use super::error::AppError;
use super::view;
use super::AppState;
use axum::extract::rejection::FormRejection;
use axum::extract::{Form, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Json, Redirect, Response};
use axum::routing::{get, post};
use axum::Router;
use serde_json::{json, Value};

use crate::config::ChaosMode;

pub(super) fn router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/", get(home))
        .route("/profile", get(profile).post(create_profile))
        .route("/profile/skill", post(save_skill))
        .route("/profile/skill/remove", post(remove_skill))
        .route("/profile/availability", post(save_availability))
        .route("/profile/goal", post(change_goal))
        .route("/gap", get(gap))
        .route("/path", get(path))
        .route("/path/agent", post(review_path))
        .route("/path/agent/apply", post(apply_agent))
        .route("/dev/chaos", post(set_chaos))
        .route("/progress", get(progress))
        .route("/plan", post(build_plan))
        .route("/plan/update", post(update_plan))
        .route("/today/start", get(start_block))
        .route("/today/done", post(mark_done))
        .route("/today/cant", post(cant_today))
        .route("/assets/htmx-2.0.11.min.js", get(htmx_js))
        .with_state(state)
}

async fn health() -> Json<Value> {
    Json(json!({
        "status": "healthy",
        "service": "learning_path_service"
    }))
}

async fn htmx_js() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=86400"),
        ],
        include_bytes!("../../assets/htmx-2.0.11.min.js").as_slice(),
    )
}

async fn home(State(state): State<AppState>) -> Result<Response, AppError> {
    view::home(&state, None)
}

async fn profile(State(state): State<AppState>) -> Result<Response, AppError> {
    view::profile(&state, None)
}

async fn gap(State(state): State<AppState>) -> Result<Response, AppError> {
    view::gap_page(&state)
}

async fn path(State(state): State<AppState>) -> Result<Response, AppError> {
    view::path_page(&state, None)
}

async fn progress(State(state): State<AppState>) -> Result<Response, AppError> {
    view::progress_page(&state)
}

async fn start_block(State(state): State<AppState>) -> Result<Response, AppError> {
    view::start(&state)
}

async fn create_profile(
    State(state): State<AppState>,
    form: Result<Form<ProfileForm>, FormRejection>,
) -> Result<Response, AppError> {
    let form = match read_form(form) {
        Ok(form) => form,
        Err(err) => return view::fail(&state, err),
    };
    match actions::create_profile(&state, form).await {
        Ok(()) => Ok(redirect("/")),
        Err(err) => view::fail(&state, err),
    }
}

async fn save_skill(
    State(state): State<AppState>,
    headers: HeaderMap,
    form: Result<Form<SkillForm>, FormRejection>,
) -> Result<Response, AppError> {
    let form = match read_form(form) {
        Ok(form) => form,
        Err(err) => return partial_or_page(&state, &headers, err),
    };
    match actions::save_skill(&state, form).await {
        Ok(()) if wants_partial(&headers) => view::live(&state, None),
        Ok(()) => Ok(redirect("/profile")),
        Err(err) => partial_or_page(&state, &headers, err),
    }
}

async fn remove_skill(
    State(state): State<AppState>,
    headers: HeaderMap,
    form: Result<Form<RemoveForm>, FormRejection>,
) -> Result<Response, AppError> {
    let form = match read_form(form) {
        Ok(form) => form,
        Err(err) => return partial_or_page(&state, &headers, err),
    };
    match actions::remove_skill(&state, form).await {
        Ok(()) if wants_partial(&headers) => view::live(&state, None),
        Ok(()) => Ok(redirect("/profile")),
        Err(err) => partial_or_page(&state, &headers, err),
    }
}

async fn save_availability(
    State(state): State<AppState>,
    form: Result<Form<AvailabilityForm>, FormRejection>,
) -> Result<Response, AppError> {
    let form = match read_form(form) {
        Ok(form) => form,
        Err(err) => return view::fail(&state, err),
    };
    match actions::save_availability(&state, form).await {
        Ok(Apply::Changed) => {
            state.store_proposal(None)?;
            Ok(redirect("/path"))
        }
        Ok(Apply::Saved | Apply::Unchanged | Apply::Stale) => Ok(redirect("/profile")),
        Err(err) => view::fail(&state, err),
    }
}

async fn change_goal(
    State(state): State<AppState>,
    form: Result<Form<GoalForm>, FormRejection>,
) -> Result<Response, AppError> {
    let form = match read_form(form) {
        Ok(form) => form,
        Err(err) => return view::fail(&state, err),
    };
    match actions::set_goal(&state, form).await {
        Ok(Apply::Changed) => {
            state.store_proposal(None)?;
            Ok(redirect("/path"))
        }
        Ok(Apply::Saved | Apply::Unchanged) => Ok(redirect("/profile")),
        Ok(Apply::Stale) => view::profile(&state, Some(STALE_NOTICE)),
        Err(err) => view::fail(&state, err),
    }
}

async fn build_plan(State(state): State<AppState>) -> Result<Response, AppError> {
    match actions::build_plan(&state).await {
        Ok(Apply::Changed | Apply::Unchanged | Apply::Saved | Apply::Stale) => Ok(redirect("/")),
        Err(err) => view::fail(&state, err),
    }
}

async fn update_plan(
    State(state): State<AppState>,
    form: Result<Form<RevisionForm>, FormRejection>,
) -> Result<Response, AppError> {
    let form = match read_form(form) {
        Ok(form) => form,
        Err(err) => return view::fail(&state, err),
    };
    match actions::update_path(&state, form).await {
        Ok(Apply::Changed) => {
            state.store_proposal(None)?;
            Ok(redirect("/path"))
        }
        Ok(Apply::Saved | Apply::Unchanged) => Ok(redirect("/path")),
        Ok(Apply::Stale) => view::path_page(&state, Some(STALE_NOTICE)),
        Err(err) => view::fail(&state, err),
    }
}

async fn mark_done(
    State(state): State<AppState>,
    form: Result<Form<RevisionForm>, FormRejection>,
) -> Result<Response, AppError> {
    let form = match read_form(form) {
        Ok(form) => form,
        Err(err) => return view::fail(&state, err),
    };
    match actions::mark_done(&state, form).await {
        Ok(Apply::Changed) => {
            state.store_proposal(None)?;
            Ok(redirect("/"))
        }
        Ok(Apply::Saved | Apply::Unchanged) => Ok(redirect("/")),
        Ok(Apply::Stale) => view::home(&state, Some(STALE_NOTICE)),
        Err(err) => view::fail(&state, err),
    }
}

async fn cant_today(
    State(state): State<AppState>,
    form: Result<Form<RevisionForm>, FormRejection>,
) -> Result<Response, AppError> {
    let form = match read_form(form) {
        Ok(form) => form,
        Err(err) => return view::fail(&state, err),
    };
    match actions::cant_today(&state, form).await {
        Ok(Apply::Changed) => {
            state.store_proposal(None)?;
            Ok(redirect("/"))
        }
        Ok(Apply::Saved | Apply::Unchanged) => Ok(redirect("/")),
        Ok(Apply::Stale) => view::home(&state, Some(STALE_NOTICE)),
        Err(err) => view::fail(&state, err),
    }
}

async fn review_path(
    State(state): State<AppState>,
    headers: HeaderMap,
    form: Result<Form<RevisionForm>, FormRejection>,
) -> Result<Response, AppError> {
    let form = match read_form(form) {
        Ok(form) => form,
        Err(err) => return view::fail(&state, err),
    };
    let outcome = match agent::review(&state, form.revision_id).await {
        Ok(outcome) => outcome,
        Err(err) => return view::fail(&state, err),
    };
    let message = outcome.message.as_deref();
    if wants_partial(&headers) {
        view::agent_fragment(&state, message)
    } else {
        view::path_with_coach(&state, message)
    }
}

async fn apply_agent(
    State(state): State<AppState>,
    form: Result<Form<RevisionForm>, FormRejection>,
) -> Result<Response, AppError> {
    let form = match read_form(form) {
        Ok(form) => form,
        Err(err) => return view::fail(&state, err),
    };
    match agent::apply_proposal(&state, form.revision_id).await {
        Ok(AgentApply::Applied) => Ok(redirect("/path")),
        Ok(AgentApply::Stale) => view::path_with_coach(&state, Some(STALE_NOTICE)),
        Ok(AgentApply::Rejected) => view::path_with_coach(
            &state,
            Some("The proposal could not be applied, so nothing was changed."),
        ),
        Err(err) => view::fail(&state, err),
    }
}

async fn set_chaos(
    State(state): State<AppState>,
    form: Result<Form<ChaosForm>, FormRejection>,
) -> Result<Response, AppError> {
    let form = match read_form(form) {
        Ok(form) => form,
        Err(err) => return view::fail(&state, err),
    };
    let Some(mode) = ChaosMode::from_name(&form.mode) else {
        return view::fail(&state, AppError::Form("Unknown chaos mode."));
    };
    state.llm.set_chaos(mode);
    Ok(redirect("/path"))
}

fn partial_or_page(
    state: &AppState,
    headers: &HeaderMap,
    err: AppError,
) -> Result<Response, AppError> {
    if err.status() == StatusCode::UNPROCESSABLE_ENTITY && wants_partial(headers) {
        let message = err.client_message();
        return view::live(state, Some(&message));
    }
    view::fail(state, err)
}

fn read_form<T>(form: Result<Form<T>, FormRejection>) -> Result<T, AppError> {
    match form {
        Ok(Form(value)) => Ok(value),
        Err(_) => {
            tracing::error!(kind = "form", "the form could not be read");
            Err(AppError::Form("The form could not be read."))
        }
    }
}

fn wants_partial(headers: &HeaderMap) -> bool {
    headers
        .get("hx-request")
        .and_then(|value| value.to_str().ok())
        == Some("true")
}

fn redirect(target: &str) -> Response {
    Redirect::to(target).into_response()
}
