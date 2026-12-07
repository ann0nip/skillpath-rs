//! Rules-only pages, called in-process. Each test gets a fresh directory.

use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use axum::Router;
use chrono::NaiveDate;
use learning_path_service::config::Config;
use learning_path_service::domain::{Catalog, FixedClock, Plan};
use learning_path_service::llm::LlmStack;
use learning_path_service::web::{router, AppState, Store};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tower::ServiceExt;

fn fresh_dir() -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    std::env::temp_dir().join(format!("skillpath-ui-{}-{nanos}-{n}", std::process::id()))
}

fn test_app(dir: &Path) -> Router {
    test_app_on(dir, NaiveDate::from_ymd_opt(2026, 12, 7).expect("monday"))
}

fn test_app_on(dir: &Path, today: NaiveDate) -> Router {
    let config = Config::from_lookup(|_| None).expect("config");
    assert!(!config.llm.is_configured());
    let catalog = Arc::new(Catalog::from_embedded().expect("catalog"));
    let clock = Arc::new(FixedClock::on(today));
    let store = Store::open(dir).expect("store");
    let llm = LlmStack::from_config(&config).expect("llm");
    router(AppState::new(config, catalog, clock, store, llm))
}

fn get(uri: &str) -> Request<Body> {
    Request::builder()
        .uri(uri)
        .body(Body::empty())
        .expect("request")
}

fn post(uri: &str, form: &str) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri(uri)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(Body::from(form.to_owned()))
        .expect("request")
}

fn post_partial(uri: &str, form: &str) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri(uri)
        .header("content-type", "application/x-www-form-urlencoded")
        .header("hx-request", "true")
        .body(Body::from(form.to_owned()))
        .expect("request")
}

async fn send(app: &Router, request: Request<Body>) -> (StatusCode, String, Option<String>) {
    let response = app.clone().oneshot(request).await.expect("response");
    let status = response.status();
    let location = response
        .headers()
        .get("location")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    let text = String::from_utf8(bytes.to_vec()).expect("utf-8");
    (status, text, location)
}

async fn follow(app: &Router, status: StatusCode, location: Option<String>) -> String {
    assert_eq!(status, StatusCode::SEE_OTHER);
    let (status, body, _) = send(app, get(&location.expect("location"))).await;
    assert_eq!(status, StatusCode::OK);
    body
}

async fn read(app: &Router, uri: &str) -> String {
    let (status, body, _) = send(app, get(uri)).await;
    assert_eq!(status, StatusCode::OK);
    body
}

fn revision_id(html: &str) -> u64 {
    let key = "name=\"revision_id\" value=\"";
    let start = html
        .find(key)
        .expect("revision field")
        .saturating_add(key.len());
    let end = html[start..].find('"').expect("end of revision");
    html[start..start + end].parse().expect("revision id")
}

fn gap_section(html: &str) -> &str {
    let start = html.find("<section id=\"gap\">").expect("gap section");
    let end = html[start..]
        .find("</section>")
        .expect("gap end")
        .saturating_add(start);
    &html[start..end]
}

fn revisions(dir: &Path) -> usize {
    Store::open(dir)
        .expect("reopen")
        .snapshot()
        .expect("snapshot")
        .revisions
        .len()
}

fn saved_plan(dir: &Path) -> Plan {
    let snap = Store::open(dir)
        .expect("reopen")
        .snapshot()
        .expect("snapshot");
    snap.revisions.last().expect("revision").plan.clone()
}

async fn save_profile(app: &Router) {
    let (status, _, location) = send(
        app,
        post(
            "/profile",
            "goal_id=rust-backend&minutes_per_day=60&days_per_week=5",
        ),
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(location.as_deref(), Some("/"));
}

async fn typescript_profile(app: &Router) {
    save_profile(app).await;
    for id in [26, 33, 49, 256, 452] {
        let (status, body, _) = send(
            app,
            post_partial("/profile/skill", &format!("skill_id={id}&level=working")),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
}

async fn build(app: &Router) {
    let (status, _, location) = send(app, post("/plan", "")).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(location.as_deref(), Some("/"));
}

fn step_item(html: &str, skill: u32) -> &str {
    let marker = format!("data-skill=\"{skill}\"");
    let at = html
        .find(&marker)
        .unwrap_or_else(|| panic!("missing skill {skill}"));
    let start = html[..at].rfind("<li").expect("list item");
    let end = html[at..].find("</li>").expect("list item end") + at;
    &html[start..end]
}

fn assert_stale(status: StatusCode, body: &str) {
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("This page was out of date, so nothing was changed."));
}

fn real_user_id() -> Option<u32> {
    let text = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = text.lines().find(|line| line.starts_with("Uid:"))?;
    line.split_whitespace().nth(1)?.parse().ok()
}

#[tokio::test]
async fn home_is_onboarding_until_a_plan_exists_and_shows_the_rules_banner() {
    let dir = fresh_dir();
    let app = test_app(&dir);
    let body = read(&app, "/").await;
    assert!(body.contains("<h1>Set up your path</h1>"));
    assert!(!body.contains("<h1>Today</h1>"));
    assert!(body.contains("LLM not configured, running on rules"));
    assert!(body.contains("value=\"rust-backend\""));

    typescript_profile(&app).await;
    build(&app).await;

    let body = read(&app, "/").await;
    assert!(body.contains("<h1>Today</h1>"));
    assert!(body.contains("LLM not configured, running on rules"));
    assert!(body.contains("data-next-skill=\"2000\""));
    assert!(body.contains("Remaining: 660 min"));
    assert!(body.contains(">Start</button>"));
    assert!(body.contains(">Done</button>"));
    assert!(body.contains(">Can't today</button>"));
}

#[tokio::test]
async fn a_skill_edit_updates_the_gap_and_leaves_the_plan() {
    let dir = fresh_dir();
    let app = test_app(&dir);
    typescript_profile(&app).await;
    build(&app).await;
    let plan = saved_plan(&dir);
    assert_eq!(revisions(&dir), 1);

    let (status, body, _) = send(
        &app,
        post_partial("/profile/skill", "skill_id=2001&level=fluent"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.starts_with("<div id=\"profile-live\">"));
    assert!(!body.contains("<!DOCTYPE"));
    assert!(!gap_section(&body).contains("Ownership"));
    assert!(body.contains("Ownership"));
    assert_eq!(revisions(&dir), 1);
    assert_eq!(saved_plan(&dir), plan);

    let (status, body, _) = send(
        &app,
        post_partial("/profile/skill", "skill_id=2001&level=aware"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(gap_section(&body).contains("Ownership"));
    assert_eq!(saved_plan(&dir), plan);
}

#[tokio::test]
async fn a_bad_form_value_uses_the_app_422() {
    let dir = fresh_dir();
    let app = test_app(&dir);
    let (status, body, _) = send(
        &app,
        post(
            "/profile/availability",
            "minutes_per_day=no&days_per_week=5",
        ),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("The form could not be read."));
    assert!(body.contains("<h1>That did not work</h1>"));
    assert!(!body.contains("Failed to deserialize"));
}

#[tokio::test]
async fn a_malformed_skill_form_uses_the_app_422() {
    let dir = fresh_dir();
    let app = test_app(&dir);
    save_profile(&app).await;
    let (status, body, _) = send(&app, post_partial("/profile/skill", "level=working")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("The form could not be read."));
    assert!(body.contains("id=\"profile-live\""));
    assert!(!body.contains("Failed to deserialize"));
}

#[tokio::test]
async fn the_picked_skill_name_is_saved() {
    let dir = fresh_dir();
    let app = test_app(&dir);
    save_profile(&app).await;
    let (status, body, _) = send(
        &app,
        post_partial("/profile/skill", "skill_id=+typescript+&level=working"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("aria-label=\"Remove TypeScript\""));
    assert!(!body.contains("Pick a skill from the list."));
    let snap = Store::open(&dir).expect("reopen").snapshot().expect("snap");
    let skills = snap.profile.expect("profile").skills;
    assert_eq!(skills.len(), 1);
    assert_eq!(skills[0].skill_id.get(), 26);
}

#[tokio::test]
async fn a_name_not_in_the_catalog_asks_for_a_list_pick() {
    let dir = fresh_dir();
    let app = test_app(&dir);
    save_profile(&app).await;
    let (status, body, _) = send(
        &app,
        post_partial("/profile/skill", "skill_id=TypeScrip&level=working"),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("Pick a skill from the list."));
    assert!(!body.contains("The form could not be read."));
    assert!(body.contains("id=\"profile-live\""));
    let snap = Store::open(&dir).expect("reopen").snapshot().expect("snap");
    assert!(snap.profile.expect("profile").skills.is_empty());
}

#[tokio::test]
async fn an_unknown_skill_is_a_422_and_not_saved() {
    let dir = fresh_dir();
    let app = test_app(&dir);
    save_profile(&app).await;
    let (status, body, _) = send(
        &app,
        post_partial("/profile/skill", "skill_id=999999&level=working"),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("Pick a skill from the list."));
    assert!(!body.contains("The form could not be read."));
    assert!(body.contains("id=\"profile-live\""));
    let snap = Store::open(&dir).expect("reopen").snapshot().expect("snap");
    assert!(snap.profile.expect("profile").skills.is_empty());

    let (status, body, _) = send(&app, post("/profile/goal", "goal_id=nope")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("Unknown goal."));
    let snap = Store::open(&dir).expect("reopen").snapshot().expect("snap");
    assert_eq!(
        snap.profile.expect("profile").goal_id.as_str(),
        "rust-backend"
    );
}

#[tokio::test]
async fn the_path_shows_the_scratch_and_saved_totals() {
    let dir = fresh_dir();
    let app = test_app(&dir);
    typescript_profile(&app).await;
    build(&app).await;
    let body = read(&app, "/path").await;
    assert!(body.contains("From scratch: 810 min · Your path: 660 min · You save 150 min"));
    assert!(body.contains("Finishes 2026-12-21"));
}

#[tokio::test]
async fn unchanged_availability_does_not_record_a_revision() {
    let dir = fresh_dir();
    let app = test_app(&dir);
    typescript_profile(&app).await;
    build(&app).await;
    let home = read(&app, "/").await;
    let id = revision_id(&home);
    assert_eq!(revisions(&dir), 1);

    for _ in 0..2 {
        let (status, _, location) = send(
            &app,
            post(
                "/profile/availability",
                "minutes_per_day=60&days_per_week=5",
            ),
        )
        .await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        assert_eq!(location.as_deref(), Some("/profile"));
        assert_eq!(revisions(&dir), 1);
        assert_eq!(revision_id(&read(&app, "/").await), id);
    }

    let (status, _, location) = send(
        &app,
        post(
            "/profile/availability",
            "minutes_per_day=60&days_per_week=5&target_date=2026-12-31",
        ),
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(location.as_deref(), Some("/profile"));
    assert_eq!(revisions(&dir), 1);
    assert_eq!(revision_id(&read(&app, "/").await), id);
    let snap = Store::open(&dir).expect("reopen").snapshot().expect("snap");
    assert_eq!(
        snap.profile.expect("profile").availability.target_date,
        Some(NaiveDate::from_ymd_opt(2026, 12, 31).expect("date"))
    );
}

#[tokio::test]
async fn changing_only_days_per_week_records_a_revision() {
    let dir = fresh_dir();
    let app = test_app(&dir);
    typescript_profile(&app).await;
    build(&app).await;
    let home = read(&app, "/").await;
    let id = revision_id(&home);
    assert_eq!(revisions(&dir), 1);

    let (status, _, location) = send(
        &app,
        post(
            "/profile/availability",
            "minutes_per_day=60&days_per_week=4",
        ),
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(location.as_deref(), Some("/path"));
    assert_eq!(revisions(&dir), 2);
    let after_days = revision_id(&read(&app, "/").await);
    assert_ne!(after_days, id);

    let (status, _, location) = send(
        &app,
        post(
            "/profile/availability",
            "minutes_per_day=30&days_per_week=4",
        ),
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(location.as_deref(), Some("/path"));
    assert_eq!(revisions(&dir), 3);
    assert_ne!(revision_id(&read(&app, "/").await), after_days);
}

#[tokio::test]
async fn saving_availability_replans_before_done() {
    let dir = fresh_dir();
    let app = test_app(&dir);
    typescript_profile(&app).await;
    build(&app).await;
    let before = saved_plan(&dir);
    assert_eq!(
        before.eta,
        NaiveDate::from_ymd_opt(2026, 12, 21).expect("eta")
    );

    let (status, _, location) = send(
        &app,
        post(
            "/profile/availability",
            "minutes_per_day=15&days_per_week=2",
        ),
    )
    .await;
    let body = follow(&app, status, location).await;
    assert!(body.contains("What changed"));
    assert_eq!(revisions(&dir), 2);
    let replanned = saved_plan(&dir);
    assert!(replanned.eta > before.eta);
    assert!(replanned
        .steps
        .iter()
        .all(|step| { step.blocks.iter().all(|block| block.minutes <= 15) }));
    let eta = replanned.eta;
    let remaining = replanned.remaining_minutes;

    let home = read(&app, "/").await;
    let (status, _, location) = send(
        &app,
        post(
            "/today/done",
            &format!("revision_id={}", revision_id(&home)),
        ),
    )
    .await;
    let _ = follow(&app, status, location).await;
    let after = saved_plan(&dir);
    assert_eq!(revisions(&dir), 3);
    assert!(after.eta <= eta);
    assert!(after.remaining_minutes < remaining);
    assert!(after
        .steps
        .iter()
        .all(|step| { step.blocks.iter().all(|block| block.minutes <= 15) }));
}

#[tokio::test]
async fn done_completes_one_block_and_lowers_the_remaining_minutes() {
    let dir = fresh_dir();
    let app = test_app(&dir);
    typescript_profile(&app).await;
    build(&app).await;
    let home = read(&app, "/").await;
    let (status, _, location) = send(
        &app,
        post(
            "/today/done",
            &format!("revision_id={}", revision_id(&home)),
        ),
    )
    .await;
    let body = follow(&app, status, location).await;
    assert!(body.contains("Remaining: 640 min"));
    assert!(body.contains("data-remaining=\"640\""));
    assert!(body.contains("data-next-part=\"2\""));
    assert_eq!(revisions(&dir), 2);
}

#[tokio::test]
async fn saturday_is_not_a_study_day() {
    let dir = fresh_dir();
    let app = test_app_on(
        &dir,
        NaiveDate::from_ymd_opt(2026, 12, 5).expect("saturday"),
    );
    typescript_profile(&app).await;
    build(&app).await;
    let body = read(&app, "/").await;
    assert!(body.contains("Not a study day"));
    assert!(!body.contains("Can't today"));
    assert_eq!(revisions(&dir), 1);
    let (status, page, _) = send(
        &app,
        post(
            "/today/cant",
            &format!("revision_id={}", revision_id(&body)),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(page.contains("today is not a study day"));
    assert_eq!(revisions(&dir), 1);
}

#[tokio::test]
async fn a_missed_day_renders_a_diff_and_adds_one_revision() {
    let dir = fresh_dir();
    let app = test_app(&dir);
    typescript_profile(&app).await;
    build(&app).await;
    let home = read(&app, "/").await;
    assert_eq!(revisions(&dir), 1);
    let (status, _, location) = send(
        &app,
        post(
            "/today/cant",
            &format!("revision_id={}", revision_id(&home)),
        ),
    )
    .await;
    let body = follow(&app, status, location).await;
    assert!(body.contains("What changed"));
    assert!(body.contains("ETA +1 day"));
    assert!(!body.contains("Can't today"));
    assert_eq!(revisions(&dir), 2);

    let again = read(&app, "/").await;
    let (status, body, _) = send(
        &app,
        post(
            "/today/cant",
            &format!("revision_id={}", revision_id(&again)),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("the plan already starts after today"));
    assert_eq!(revisions(&dir), 2);
}

#[tokio::test]
async fn a_goal_change_renders_a_diff_and_stores_the_goal_in_both_places() {
    let dir = fresh_dir();
    let app = test_app(&dir);
    typescript_profile(&app).await;
    build(&app).await;
    let home = read(&app, "/").await;
    let (status, _, location) = send(
        &app,
        post(
            "/profile/goal",
            &format!(
                "goal_id=rust-fundamentals&revision_id={}",
                revision_id(&home)
            ),
        ),
    )
    .await;
    let body = follow(&app, status, location).await;
    assert!(body.contains("<h1>Path</h1>"));
    assert!(body.contains("What changed"));
    assert!(body.contains("Removed "));
    assert_eq!(revisions(&dir), 2);

    let snap = Store::open(&dir).expect("reload").snapshot().expect("snap");
    let profile = snap.profile.expect("profile");
    let latest = snap.revisions.last().expect("revision");
    assert_eq!(profile.goal_id.as_str(), "rust-fundamentals");
    assert_eq!(latest.goal_id.as_str(), "rust-fundamentals");
    assert_eq!(profile.goal_id, latest.goal_id);
}

#[tokio::test]
async fn updating_the_path_adds_one_revision() {
    let dir = fresh_dir();
    let app = test_app(&dir);
    typescript_profile(&app).await;
    build(&app).await;
    let path = read(&app, "/path").await;
    let (status, _, location) = send(
        &app,
        post(
            "/plan/update",
            &format!("revision_id={}", revision_id(&path)),
        ),
    )
    .await;
    let body = follow(&app, status, location).await;
    assert!(body.contains("What changed"));
    assert_eq!(revisions(&dir), 2);
}

#[tokio::test]
async fn a_stale_revision_does_not_apply_on_any_plan_form() {
    let dir = fresh_dir();
    let app = test_app(&dir);
    typescript_profile(&app).await;
    build(&app).await;
    let home = read(&app, "/").await;
    let id = revision_id(&home);
    let (status, _, location) = send(&app, post("/today/done", &format!("revision_id={id}"))).await;
    let _ = follow(&app, status, location).await;
    let kept = saved_plan(&dir);
    assert_eq!(revisions(&dir), 2);

    let (status, body, _) = send(&app, post("/today/done", &format!("revision_id={id}"))).await;
    assert_stale(status, &body);
    let (status, body, _) = send(&app, post("/today/cant", &format!("revision_id={id}"))).await;
    assert_stale(status, &body);
    let (status, body, _) = send(
        &app,
        post(
            "/profile/goal",
            &format!("goal_id=rust-web&revision_id={id}"),
        ),
    )
    .await;
    assert_stale(status, &body);
    let (status, body, _) = send(&app, post("/plan/update", &format!("revision_id={id}"))).await;
    assert_stale(status, &body);

    assert_eq!(revisions(&dir), 2);
    assert_eq!(saved_plan(&dir), kept);
    let snap = Store::open(&dir).expect("reopen").snapshot().expect("snap");
    assert_eq!(
        snap.profile.expect("profile").goal_id.as_str(),
        "rust-backend"
    );
}

#[tokio::test]
async fn today_survives_a_new_app_on_the_same_folder() {
    let dir = fresh_dir();
    let app = test_app(&dir);
    typescript_profile(&app).await;
    build(&app).await;
    let first = read(&app, "/").await;
    drop(app);
    let reloaded = test_app(&dir);
    let second = read(&reloaded, "/").await;
    assert!(second.contains("<h1>Today</h1>"));
    assert!(second.contains("data-next-skill=\"2000\""));
    assert!(second.contains("data-next-part=\"1\""));
    assert!(second.contains("Remaining: 660 min"));
    assert!(first.contains("data-next-skill=\"2000\""));
    assert!(second.contains("LLM not configured, running on rules"));
}

#[tokio::test]
async fn cargo_and_testing_at_working_becomes_a_zero_minute_skip() {
    let dir = fresh_dir();
    let app = test_app(&dir);
    typescript_profile(&app).await;
    build(&app).await;
    let (status, _, _) = send(
        &app,
        post_partial("/profile/skill", "skill_id=2010&level=working"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(revisions(&dir), 1);
    let path = read(&app, "/path").await;
    let (status, _, location) = send(
        &app,
        post(
            "/plan/update",
            &format!("revision_id={}", revision_id(&path)),
        ),
    )
    .await;
    let body = follow(&app, status, location).await;
    assert!(body.contains("data-skill=\"2010\" data-action=\"skip\" data-minutes=\"0\""));
    assert_eq!(revisions(&dir), 2);
}

#[tokio::test]
async fn a_half_done_step_dropped_by_the_new_goal_keeps_its_label() {
    let dir = fresh_dir();
    let app = test_app(&dir);
    typescript_profile(&app).await;
    build(&app).await;
    let fresh = read(&app, "/path").await;
    assert!(!fresh.contains("from your previous goal"));
    let home = read(&app, "/").await;
    let (status, _, location) = send(
        &app,
        post(
            "/today/done",
            &format!("revision_id={}", revision_id(&home)),
        ),
    )
    .await;
    let home = follow(&app, status, location).await;
    let (status, _, location) = send(
        &app,
        post(
            "/profile/goal",
            &format!(
                "goal_id=rust-fundamentals&revision_id={}",
                revision_id(&home)
            ),
        ),
    )
    .await;
    let body = follow(&app, status, location).await;
    let item = step_item(&body, 2000);
    assert!(item.contains("from your previous goal"));
    assert_eq!(body.matches("from your previous goal").count(), 1);
    assert_eq!(revisions(&dir), 3);
}

#[tokio::test]
async fn rust_web_totals_follow_the_replanned_path() {
    let dir = fresh_dir();
    let app = test_app(&dir);
    typescript_profile(&app).await;
    build(&app).await;
    let home = read(&app, "/").await;
    let (status, _, location) = send(
        &app,
        post(
            "/profile/goal",
            &format!("goal_id=rust-web&revision_id={}", revision_id(&home)),
        ),
    )
    .await;
    let body = follow(&app, status, location).await;
    assert!(body.contains("From scratch: 570 min · Your path: 450 min · You save 120 min"));
}

#[tokio::test]
async fn a_read_only_store_returns_a_generic_500() {
    if real_user_id() == Some(0) {
        eprintln!("skipped read-only store test: running as root");
        return;
    }
    let dir = fresh_dir();
    let app = test_app(&dir);
    typescript_profile(&app).await;
    build(&app).await;
    let before = saved_plan(&dir);
    let home = read(&app, "/").await;
    let original = std::fs::metadata(&dir).expect("metadata").permissions();
    let mut readonly = original.clone();
    readonly.set_readonly(true);
    std::fs::set_permissions(&dir, readonly).expect("readonly");

    let (status, body, _) = send(
        &app,
        post(
            "/today/done",
            &format!("revision_id={}", revision_id(&home)),
        ),
    )
    .await;
    std::fs::set_permissions(&dir, original).expect("restore");

    if status == StatusCode::SEE_OTHER {
        eprintln!("skipped read-only store test: the directory still accepted a write");
        return;
    }
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(body, "Something went wrong.");
    assert!(!body.contains(&dir.display().to_string()));
    let still = read(&app, "/").await;
    assert_eq!(revision_id(&still), revision_id(&home));
    assert!(still.contains(&format!("Remaining: {} min", before.remaining_minutes)));
    assert_eq!(saved_plan(&dir).remaining_minutes, before.remaining_minutes);
    assert_eq!(revisions(&dir), 1);
}

#[tokio::test]
async fn htmx_is_served_by_the_app() {
    let dir = fresh_dir();
    let app = test_app(&dir);
    let (status, body, _) = send(&app, get("/assets/htmx-2.0.11.min.js")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("htmx"));
    assert!(body.contains("2.0.11"));
}
