//! The path coach with the reply shape a local `qwen2.5:7b` sends for the demo
//! profile: one line of JSON, no fences, the four wire fields per item, and two
//! steps moved from learn straight to skip. The reasons here are written for the
//! test; no model text is stored.

mod common;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use axum::Router;
use chrono::NaiveDate;
use learning_path_service::domain::{Catalog, FixedClock};
use learning_path_service::llm::{LlmResponse, LlmStack, ScriptedLlm, Turn};
use learning_path_service::web::{router, AppState, Store};
use tower::ServiceExt;

/// First reply: 2007 and 2010 go from learn to skip, past the one-level rule.
const FIRST: &str = r#"{"adjustments":[{"skill_id":2004,"action":"review","because_skill_id":26,"reason":"Eight years of TypeScript interfaces cover much of traits."},{"skill_id":2007,"action":"skip","because_skill_id":33,"reason":"Six years of Node.js make an async runtime familiar."},{"skill_id":2009,"action":"review","because_skill_id":256,"reason":"Eight years of JSON make serde shapes familiar."},{"skill_id":2008,"action":"review","because_skill_id":49,"reason":"Five years of Express.js map onto routes and handlers."},{"skill_id":2010,"action":"skip","because_skill_id":452,"reason":"Four years of Jest cover writing test cases."}]}"#;

/// The repair the model sends when it sees its own reply as an assistant turn:
/// 2007 corrected to review, 2010 left out.
const REPAIRED: &str = r#"{"adjustments":[{"skill_id":2004,"action":"review","because_skill_id":26,"reason":"Eight years of TypeScript interfaces cover much of traits."},{"skill_id":2007,"action":"review","because_skill_id":33,"reason":"Six years of Node.js make an async runtime familiar."},{"skill_id":2009,"action":"review","because_skill_id":256,"reason":"Eight years of JSON make serde shapes familiar."},{"skill_id":2008,"action":"review","because_skill_id":49,"reason":"Five years of Express.js map onto routes and handlers."}]}"#;

fn monday() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 7).expect("monday")
}

fn fresh_dir() -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    std::env::temp_dir().join(format!(
        "skillpath-coach-replies-{}-{nanos}-{n}",
        std::process::id()
    ))
}

fn scripted(dir: &Path, script: ScriptedLlm) -> Router {
    let config = common::stack_config(&[]);
    let llm = LlmStack::with_provider(&config, script);
    let catalog = std::sync::Arc::new(Catalog::from_embedded().expect("catalog"));
    let clock = std::sync::Arc::new(FixedClock::on(monday()));
    let store = Store::open(dir).expect("store");
    store
        .seed_demo(catalog.as_ref(), config.block_minutes, clock.as_ref())
        .expect("seed");
    router(AppState::new(config, catalog, clock, store, llm))
}

async fn send(app: &Router, request: Request<Body>) -> (StatusCode, String) {
    let response = app.clone().oneshot(request).await.expect("response");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    (status, String::from_utf8(bytes.to_vec()).expect("utf-8"))
}

/// The revision the path page offers to the coach.
async fn revision_id(app: &Router) -> String {
    let get = Request::builder()
        .uri("/path")
        .body(Body::empty())
        .expect("request");
    let (status, page) = send(app, get).await;
    assert_eq!(status, StatusCode::OK);
    let key = "name=\"revision_id\" value=\"";
    let start = page.find(key).expect("revision field") + key.len();
    let end = start + page[start..].find('"').expect("end");
    page[start..end].to_owned()
}

async fn ask_coach(app: &Router) -> String {
    let revision = revision_id(app).await;
    let post = Request::builder()
        .method("POST")
        .uri("/path/agent")
        .header("content-type", "application/x-www-form-urlencoded")
        .header("hx-request", "true")
        .body(Body::from(format!("revision_id={revision}")))
        .expect("request");
    let (status, panel) = send(app, post).await;
    assert_eq!(status, StatusCode::OK);
    panel
}

#[tokio::test]
async fn a_two_level_jump_is_repaired_and_the_proposal_shows() {
    let dir = fresh_dir();
    let script = ScriptedLlm::steps(vec![
        Ok(LlmResponse::new(FIRST)),
        Ok(LlmResponse::new(REPAIRED)),
    ]);
    let app = scripted(&dir, script.clone());

    let panel = ask_coach(&app).await;

    assert!(panel.contains(">Apply</button>"), "{panel}");
    assert!(panel.contains("The agent proposes 4 cheaper steps"));
    assert!(panel.contains("Curated:"));
    assert!(panel.contains("Agent:</span> Six years of Node.js make an async runtime familiar."));
    assert!(!panel.contains("Four years of Jest"));
    assert!(!panel.contains("The reply was not usable."));
    assert!(!panel.contains("test-key"));

    assert_eq!(script.calls(), 2);
    let requests = script.requests();
    assert!(requests[0].history.is_empty());
    let repair = &requests[1];
    assert_eq!(repair.system, requests[0].system);
    assert_eq!(
        repair.history,
        vec![Turn {
            user: requests[0].user.clone(),
            assistant: FIRST.to_owned(),
        }]
    );
    assert!(repair.user.contains(
        "- skill 2007 cannot change from learn to skip; only one level cheaper is allowed"
    ));
    assert!(repair.user.contains(
        "- skill 2010 cannot change from learn to skip; only one level cheaper is allowed"
    ));
    assert!(repair.user.contains("Leave out any item you cannot fix"));
    assert!(!repair.user.contains("Adjustable steps"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn the_same_jump_after_the_repair_is_still_not_usable() {
    let dir = fresh_dir();
    let script = ScriptedLlm::always(Ok(LlmResponse::new(FIRST)));
    let app = scripted(&dir, script.clone());

    let panel = ask_coach(&app).await;

    assert!(panel.contains("The reply was not usable."), "{panel}");
    assert!(!panel.contains(">Apply</button>"));
    assert_eq!(script.calls(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_repair_that_leaves_out_every_item_changes_nothing() {
    let dir = fresh_dir();
    let script = ScriptedLlm::steps(vec![
        Ok(LlmResponse::new(FIRST)),
        Ok(LlmResponse::new(r#"{"adjustments":[]}"#)),
    ]);
    let app = scripted(&dir, script.clone());
    let before = revision_id(&app).await;

    let panel = ask_coach(&app).await;

    assert!(
        panel.contains("The agent found nothing to change."),
        "{panel}"
    );
    assert!(!panel.contains(">Apply</button>"));
    assert!(!panel.contains("Agent unavailable"));
    assert_eq!(script.calls(), 2);
    assert_eq!(revision_id(&app).await, before);
    let _ = std::fs::remove_dir_all(&dir);
}
