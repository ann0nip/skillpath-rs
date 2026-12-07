//! Path coach through the pages. No network: a scripted model, or no key at all.

mod common;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use axum::Router;
use chrono::NaiveDate;
use learning_path_service::config::{
    ChaosMode, Config, LLM_ACTION_TIMEOUT_MS, LLM_BREAKER_THRESHOLD, LLM_CHAOS, LLM_RETRIES,
    LLM_TIMEOUT_MS,
};
use learning_path_service::domain::{Catalog, FixedClock, RevisionSource};
use learning_path_service::llm::{
    LlmError, LlmResponse, LlmStack, ScriptedLlm, CHAOS_BAD_IDS, NOTICE_BREAKER_OPEN,
    NOTICE_KEY_REJECTED, NOTICE_NOT_CONFIGURED,
};
use learning_path_service::web::{router, AppState, Store};
use tower::ServiceExt;

const MONDAY: fn() -> NaiveDate = || NaiveDate::from_ymd_opt(2026, 12, 7).expect("monday");

const VALID: &str = r#"{"adjustments":[{"skill_id":2004,"action":"review","because_skill_id":26,"reason":"TypeScript interfaces cover part of traits."}]}"#;

fn fresh_dir() -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    std::env::temp_dir().join(format!(
        "skillpath-agent-{}-{nanos}-{n}",
        std::process::id()
    ))
}

fn seeded(dir: &Path, config: Config, llm: LlmStack) -> Router {
    let catalog = std::sync::Arc::new(Catalog::from_embedded().expect("catalog"));
    let clock = std::sync::Arc::new(FixedClock::on(MONDAY()));
    let store = Store::open(dir).expect("store");
    store
        .seed_demo(catalog.as_ref(), config.block_minutes, clock.as_ref())
        .expect("seed");
    router(AppState::new(config, catalog, clock, store, llm))
}

fn scripted(dir: &Path, script: ScriptedLlm, extra: &[(&str, &str)]) -> Router {
    let config = common::stack_config(extra);
    let llm = LlmStack::with_provider(&config, script);
    seeded(dir, config, llm)
}

fn no_key(dir: &Path) -> Router {
    let config = Config::from_lookup(|_| None).expect("config");
    assert!(!config.llm.is_configured());
    let llm = LlmStack::from_config(&config).expect("llm");
    seeded(dir, config, llm)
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

fn get(uri: &str) -> Request<Body> {
    Request::builder()
        .uri(uri)
        .body(Body::empty())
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

async fn read(app: &Router, uri: &str) -> String {
    let (status, body, _) = send(app, get(uri)).await;
    assert_eq!(status, StatusCode::OK);
    body
}

async fn follow(app: &Router, status: StatusCode, location: Option<String>) -> String {
    assert_eq!(status, StatusCode::SEE_OTHER);
    read(app, &location.expect("location")).await
}

fn revision_count(dir: &Path) -> usize {
    Store::open(dir)
        .expect("reopen")
        .snapshot()
        .expect("snapshot")
        .revisions
        .len()
}

fn revision_id(html: &str) -> u64 {
    let key = "name=\"revision_id\" value=\"";
    let start = html
        .find(key)
        .expect("revision field")
        .saturating_add(key.len());
    let end = html[start..].find('"').expect("end");
    html[start..start + end].parse().expect("revision id")
}

fn steps_html(body: &str) -> String {
    let start = body.find("<ol id=\"path-steps\">").expect("steps");
    let end = body[start..]
        .find("</ol>")
        .expect("steps end")
        .saturating_add(start + "</ol>".len());
    body[start..end].to_owned()
}

fn assert_unchanged(dir: &Path, before: usize) {
    assert_eq!(revision_count(dir), before);
}

fn assert_no_key(body: &str) {
    assert!(!body.contains("test-key"));
}

fn banner_fragment_has(body: &str, text: &str) -> bool {
    let Some(at) = body.find("id=\"status-banner\"") else {
        return false;
    };
    let rest = &body[at..];
    let end = rest
        .find("</p>")
        .map(|index| index + at)
        .unwrap_or(body.len());
    body[at..end].contains(text)
}

#[tokio::test]
async fn a_valid_proposal_applies_as_an_agent_revision() {
    let dir = fresh_dir();
    let script = ScriptedLlm::always(Ok(LlmResponse::new(VALID)));
    let app = scripted(&dir, script, &[]);
    let before = read(&app, "/path").await;
    let id = revision_id(&before);
    assert_eq!(revision_count(&dir), 1);
    assert!(!before.contains("class=\"badge\">LLM"));

    let (status, panel, _) = send(
        &app,
        post_partial("/path/agent", &format!("revision_id={id}")),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!panel.contains("<!DOCTYPE"));
    assert!(panel.contains(">Apply</button>"));
    assert!(panel.contains("With the agent"));
    assert!(panel.contains("The agent saves 20 more min"));
    assert!(panel.contains("Curated:"));
    assert!(panel.contains("Agent:"));
    assert!(panel.contains("Interfaces and generics map onto traits only in part"));
    assert!(panel.contains("TypeScript interfaces cover part of traits."));
    assert_no_key(&panel);
    assert_eq!(revision_count(&dir), 1);

    let (status, _, location) = send(
        &app,
        post("/path/agent/apply", &format!("revision_id={id}")),
    )
    .await;
    let page = follow(&app, status, location).await;
    assert!(page.contains("class=\"badge\">LLM"));
    assert!(page.contains("TypeScript interfaces cover part of traits."));
    assert!(page.contains("Traits changed from Learn to Review"));
    assert!(page.contains("Your path: 640 min"));
    assert_no_key(&page);
    assert_eq!(revision_count(&dir), 2);

    let snap = Store::open(&dir).expect("reopen").snapshot().expect("snap");
    assert_eq!(snap.revisions[1].source, RevisionSource::Agent);
    assert!(snap.revisions[1].plan.total_minutes < snap.revisions[0].plan.total_minutes);
    let traits = snap.revisions[1]
        .plan
        .steps
        .iter()
        .find(|step| step.skill_id.get() == 2004)
        .expect("traits");
    assert_eq!(traits.origin, learning_path_service::domain::Origin::Llm);
    assert!(traits.minutes < 45);

    let (status, again, _) = send(
        &app,
        post(
            "/path/agent/apply",
            &format!("revision_id={}", revision_id(&page)),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(again.contains("This page was out of date, so nothing was changed."));
    assert_eq!(revision_count(&dir), 2);
}

#[tokio::test]
async fn a_second_review_cannot_skip_a_step_the_agent_already_changed() {
    let dir = fresh_dir();
    let skip = r#"{"adjustments":[{"skill_id":2004,"action":"skip","because_skill_id":26,"reason":"A second pass would skip it."}]}"#;
    let script = ScriptedLlm::steps(vec![
        Ok(LlmResponse::new(VALID)),
        Ok(LlmResponse::new(skip)),
        Ok(LlmResponse::new(skip)),
    ]);
    let app = scripted(&dir, script.clone(), &[]);
    let id = revision_id(&read(&app, "/path").await);
    let (status, panel, _) = send(
        &app,
        post_partial("/path/agent", &format!("revision_id={id}")),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(panel.contains(">Apply</button>"));
    let (status, _, location) = send(
        &app,
        post("/path/agent/apply", &format!("revision_id={id}")),
    )
    .await;
    let page = follow(&app, status, location).await;
    assert_eq!(revision_count(&dir), 2);

    let (status, panel, _) = send(
        &app,
        post_partial(
            "/path/agent",
            &format!("revision_id={}", revision_id(&page)),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(panel.contains("The reply was not usable."));
    assert!(!panel.contains(">Apply</button>"));
    let asked = &script.requests()[1].user;
    assert!(
        !asked.contains("2004"),
        "the prompt listed a step the agent already changed: {asked}"
    );
    assert_eq!(revision_count(&dir), 2);
    let snap = Store::open(&dir).expect("reopen").snapshot().expect("snap");
    let traits = snap
        .revisions
        .last()
        .expect("revision")
        .plan
        .steps
        .iter()
        .find(|step| step.skill_id.get() == 2004)
        .expect("traits");
    assert_eq!(traits.action, learning_path_service::domain::Action::Review);
}

#[tokio::test]
async fn an_empty_reply_clears_the_proposal() {
    let dir = fresh_dir();
    let script = ScriptedLlm::always(Ok(LlmResponse::new(r#"{"adjustments":[]}"#)));
    let app = scripted(&dir, script, &[]);
    let id = revision_id(&read(&app, "/path").await);
    let (status, panel, _) = send(
        &app,
        post_partial("/path/agent", &format!("revision_id={id}")),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(panel.contains("The agent found nothing to change."));
    assert!(!panel.contains(">Apply</button>"));
    assert_eq!(revision_count(&dir), 1);

    let (status, page, _) = send(
        &app,
        post("/path/agent/apply", &format!("revision_id={id}")),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let notice = "This page was out of date, so nothing was changed.";
    assert_eq!(page.matches(notice).count(), 1);
    assert_eq!(revision_count(&dir), 1);
}

#[tokio::test]
async fn no_key_explains_and_stores_nothing() {
    let dir = fresh_dir();
    let app = no_key(&dir);
    let page = read(&app, "/path").await;
    assert!(page.contains(NOTICE_NOT_CONFIGURED));
    assert!(page.contains("Review my path with the agent"));
    assert!(!page.contains("Demo controls"));
    let id = revision_id(&page);
    let (status, panel, _) = send(
        &app,
        post_partial("/path/agent", &format!("revision_id={id}")),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(panel.contains(NOTICE_NOT_CONFIGURED));
    assert!(!panel.contains(">Apply</button>"));
    assert_eq!(revision_count(&dir), 1);
    let (status, stale, _) = send(
        &app,
        post("/path/agent/apply", &format!("revision_id={id}")),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(stale.contains("This page was out of date, so nothing was changed."));
    assert_eq!(revision_count(&dir), 1);
}

#[tokio::test]
async fn a_rejected_key_stops_until_chaos_clears_it() {
    let dir = fresh_dir();
    let script = ScriptedLlm::always(Err(LlmError::KeyRejected));
    let app = scripted(&dir, script.clone(), &[(LLM_RETRIES, "0")]);
    let id = revision_id(&read(&app, "/path").await);
    let (status, panel, _) = send(
        &app,
        post_partial("/path/agent", &format!("revision_id={id}")),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(panel.contains(NOTICE_KEY_REJECTED));
    assert!(banner_fragment_has(&panel, NOTICE_KEY_REJECTED));
    assert_eq!(script.calls(), 1);
    assert_eq!(revision_count(&dir), 1);
    assert_no_key(&panel);

    let next = read(&app, "/path").await;
    assert!(next.contains("id=\"status-banner\""));
    assert!(next.contains(NOTICE_KEY_REJECTED));

    let (status, panel, _) = send(
        &app,
        post_partial("/path/agent", &format!("revision_id={id}")),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(panel.contains(NOTICE_KEY_REJECTED));
    assert_eq!(script.calls(), 1);
    assert_eq!(revision_count(&dir), 1);

    let (status, _, location) = send(&app, post("/dev/chaos", "mode=ok")).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(location.as_deref(), Some("/path"));
    let (status, _, _) = send(
        &app,
        post_partial("/path/agent", &format!("revision_id={id}")),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(script.calls(), 2);
}

#[tokio::test]
async fn a_timeout_names_the_per_call_limit() {
    let dir = fresh_dir();
    let script = ScriptedLlm::always(Ok(LlmResponse::new(VALID)));
    let app = scripted(
        &dir,
        script.clone(),
        &[(LLM_CHAOS, "timeout"), (LLM_RETRIES, "1")],
    );
    let before = read(&app, "/path").await;
    let steps = steps_html(&before);
    let id = revision_id(&before);
    let (status, page, _) = send(&app, post("/path/agent", &format!("revision_id={id}"))).await;
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains("<!DOCTYPE"));
    assert!(page.contains("The model call timed out (limit 1 s, 2 tries)."));
    assert_eq!(steps_html(&page), steps);
    assert_eq!(script.calls(), 0);
    assert_eq!(revision_count(&dir), 1);
    assert_no_key(&page);
}

#[tokio::test]
async fn unavailable_names_5xx_and_429() {
    for status_code in [503u16, 429] {
        let dir = fresh_dir();
        let script = ScriptedLlm::always(Err(LlmError::Unavailable {
            status: status_code,
        }));
        let app = scripted(&dir, script.clone(), &[(LLM_RETRIES, "0")]);
        let id = revision_id(&read(&app, "/path").await);
        let (status, panel, _) = send(
            &app,
            post_partial("/path/agent", &format!("revision_id={id}")),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{status_code}");
        assert!(
            panel.contains("The provider is unavailable. Try again."),
            "{status_code}"
        );
        assert_eq!(script.calls(), 1, "{status_code}");
        assert_eq!(revision_count(&dir), 1, "{status_code}");
    }
}

#[tokio::test]
async fn a_refused_status_names_the_code() {
    let dir = fresh_dir();
    let script = ScriptedLlm::always(Err(LlmError::BadStatus { status: 404 }));
    let app = scripted(&dir, script, &[]);
    let id = revision_id(&read(&app, "/path").await);
    let (status, panel, _) = send(
        &app,
        post_partial("/path/agent", &format!("revision_id={id}")),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(panel.contains("The provider refused the request (HTTP 404). Check LLM_MODEL."));
    assert_eq!(revision_count(&dir), 1);
    assert_no_key(&panel);
}

#[tokio::test]
async fn an_open_breaker_shares_its_notice() {
    let dir = fresh_dir();
    let script = ScriptedLlm::always(Ok(LlmResponse::new("unused")));
    let app = scripted(
        &dir,
        script.clone(),
        &[(LLM_RETRIES, "0"), (LLM_BREAKER_THRESHOLD, "2")],
    );
    let (status, _, location) = send(&app, post("/dev/chaos", "mode=error")).await;
    assert_eq!(location.as_deref(), Some("/path"));
    assert_eq!(status, StatusCode::SEE_OTHER);
    let id = revision_id(&read(&app, "/path").await);
    for _ in 0..2 {
        let (status, panel, _) = send(
            &app,
            post_partial("/path/agent", &format!("revision_id={id}")),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(panel.contains("The provider is unavailable. Try again."));
    }
    assert_eq!(script.calls(), 0);
    let (status, panel, _) = send(
        &app,
        post_partial("/path/agent", &format!("revision_id={id}")),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(panel.contains(NOTICE_BREAKER_OPEN));
    assert!(banner_fragment_has(&panel, NOTICE_BREAKER_OPEN));
    assert_eq!(revision_count(&dir), 1);
    assert_eq!(script.calls(), 0);
}

#[tokio::test]
async fn the_action_cap_names_the_overall_limit() {
    let dir = fresh_dir();
    let script = ScriptedLlm::always(Ok(LlmResponse::new(VALID)));
    let app = scripted(
        &dir,
        script,
        &[
            (LLM_CHAOS, "slow"),
            (LLM_TIMEOUT_MS, "30000"),
            (LLM_ACTION_TIMEOUT_MS, "1000"),
            (LLM_RETRIES, "0"),
        ],
    );
    let id = revision_id(&read(&app, "/path").await);
    let started = std::time::Instant::now();
    let (status, panel, _) = send(
        &app,
        post_partial("/path/agent", &format!("revision_id={id}")),
    )
    .await;
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
    assert_eq!(status, StatusCode::OK);
    assert!(panel.contains("Stopped at the 1 s limit."));
    assert_eq!(revision_count(&dir), 1);
}

#[tokio::test]
async fn invalid_json_keeps_the_rules_path() {
    let dir = fresh_dir();
    let script = ScriptedLlm::always(Ok(LlmResponse::new(VALID)));
    let app = scripted(&dir, script.clone(), &[(LLM_CHAOS, "garbage")]);
    let before = read(&app, "/path").await;
    let steps = steps_html(&before);
    let id = revision_id(&before);
    let (status, page, _) = send(&app, post("/path/agent", &format!("revision_id={id}"))).await;
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains("The reply was not usable."));
    assert_eq!(script.calls(), 0);
    assert_eq!(steps_html(&page), steps);
    assert_eq!(revision_count(&dir), 1);
    let after = read(&app, "/path").await;
    assert_eq!(steps_html(&after), steps);
}

#[tokio::test]
async fn a_wrong_shape_is_not_usable() {
    let dir = fresh_dir();
    let script = ScriptedLlm::always(Ok(LlmResponse::new(r#"{"ids":[1]}"#)));
    let app = scripted(&dir, script, &[]);
    let id = revision_id(&read(&app, "/path").await);
    let (status, panel, _) = send(
        &app,
        post_partial("/path/agent", &format!("revision_id={id}")),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(panel.contains("The reply was not usable."));
    assert!(!panel.contains(">Apply</button>"));
    assert_eq!(revision_count(&dir), 1);
}

#[tokio::test]
async fn a_hallucinated_id_can_be_repaired() {
    let dir = fresh_dir();
    let script = ScriptedLlm::steps(vec![
        Ok(LlmResponse::new(CHAOS_BAD_IDS)),
        Ok(LlmResponse::new(VALID)),
    ]);
    let app = scripted(&dir, script.clone(), &[]);
    let id = revision_id(&read(&app, "/path").await);
    let (status, panel, _) = send(
        &app,
        post_partial("/path/agent", &format!("revision_id={id}")),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(panel.contains(">Apply</button>"));
    assert!(panel.contains("TypeScript interfaces cover part of traits."));
    assert_eq!(script.calls(), 2);
    let repair = &script.requests()[1].user;
    assert!(repair.contains("skill 999999 is not in the catalog"));
    assert_eq!(revision_count(&dir), 1);
    assert_no_key(&panel);
}

#[tokio::test]
async fn a_hallucinated_id_twice_is_not_usable() {
    let dir = fresh_dir();
    let script = ScriptedLlm::always(Ok(LlmResponse::new(CHAOS_BAD_IDS)));
    let app = scripted(&dir, script.clone(), &[]);
    let id = revision_id(&read(&app, "/path").await);
    let (status, panel, _) = send(
        &app,
        post_partial("/path/agent", &format!("revision_id={id}")),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        panel.contains("The agent named a skill that is not in the catalog. Nothing was changed.")
    );
    assert!(!panel.contains("The reply was not usable."));
    assert_eq!(script.calls(), 2);
    assert_eq!(revision_count(&dir), 1);
}

enum Prep {
    Nothing,
    Started,
    Unaware,
}

struct RuleCase {
    name: &'static str,
    body: &'static str,
    prepare: Prep,
    notice: &'static str,
}

const UNUSABLE: &str = "The reply was not usable.";
const UNKNOWN_SKILL: &str =
    "The agent named a skill that is not in the catalog. Nothing was changed.";

async fn prepare(app: &Router, dir: &Path, kind: Prep) {
    match kind {
        Prep::Nothing => {}
        Prep::Unaware => {
            let (status, _, location) =
                send(app, post("/profile/skill", "skill_id=26&level=aware")).await;
            assert_eq!(status, StatusCode::SEE_OTHER);
            assert_eq!(location.as_deref(), Some("/profile"));
        }
        Prep::Started => {
            for _ in 0..40 {
                let page = read(app, "/path").await;
                let snap = Store::open(dir).expect("reopen").snapshot().expect("snap");
                let started = snap
                    .revisions
                    .last()
                    .expect("plan")
                    .plan
                    .steps
                    .iter()
                    .any(|step| {
                        step.skill_id.get() == 2004 && step.done_blocks > 0 && !step.is_done()
                    });
                if started {
                    return;
                }
                let id = revision_id(&page);
                let (status, _, location) =
                    send(app, post("/today/done", &format!("revision_id={id}"))).await;
                assert_eq!(status, StatusCode::SEE_OTHER);
                assert_eq!(location.as_deref(), Some("/"));
            }
            panic!("traits never started");
        }
    }
}

#[tokio::test]
async fn adjustments_that_break_the_rules_are_not_usable() {
    let cases = [
        RuleCase {
            name: "learn to skip",
            body: r#"{"adjustments":[{"skill_id":2004,"action":"skip","because_skill_id":26,"reason":"too far"}]}"#,
            prepare: Prep::Nothing,
            notice: UNUSABLE,
        },
        RuleCase {
            name: "started step",
            body: r#"{"adjustments":[{"skill_id":2004,"action":"review","because_skill_id":26,"reason":"already started"}]}"#,
            prepare: Prep::Started,
            notice: UNUSABLE,
        },
        RuleCase {
            name: "no curated transfer",
            body: r#"{"adjustments":[{"skill_id":2000,"action":"review","because_skill_id":26,"reason":"no transfer"}]}"#,
            prepare: Prep::Nothing,
            notice: UNUSABLE,
        },
        RuleCase {
            name: "unknown because",
            body: r#"{"adjustments":[{"skill_id":2004,"action":"review","because_skill_id":999999,"reason":"invented"}]}"#,
            prepare: Prep::Nothing,
            notice: UNKNOWN_SKILL,
        },
        RuleCase {
            name: "because is not a transfer source",
            body: r#"{"adjustments":[{"skill_id":2004,"action":"review","because_skill_id":33,"reason":"node is not a source"}]}"#,
            prepare: Prep::Nothing,
            notice: UNUSABLE,
        },
        RuleCase {
            name: "because is not known",
            body: r#"{"adjustments":[{"skill_id":2004,"action":"review","because_skill_id":26,"reason":"only aware"}]}"#,
            prepare: Prep::Unaware,
            notice: UNUSABLE,
        },
        RuleCase {
            name: "duplicate",
            body: r#"{"adjustments":[{"skill_id":2004,"action":"review","because_skill_id":26,"reason":"once"},{"skill_id":2004,"action":"review","because_skill_id":26,"reason":"twice"}]}"#,
            prepare: Prep::Nothing,
            notice: UNUSABLE,
        },
    ];
    for case in cases {
        let dir = fresh_dir();
        let script = ScriptedLlm::always(Ok(LlmResponse::new(case.body)));
        let app = scripted(&dir, script, &[]);
        prepare(&app, &dir, case.prepare).await;
        let before = revision_count(&dir);
        let id = revision_id(&read(&app, "/path").await);
        let (status, panel, _) = send(
            &app,
            post_partial("/path/agent", &format!("revision_id={id}")),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{}", case.name);
        assert!(panel.contains(case.notice), "{}", case.name);
        assert!(!panel.contains(">Apply</button>"), "{}", case.name);
        assert_unchanged(&dir, before);
    }
}

/// With one year in each skill, no source can justify a cheaper step, so the
/// coach answers without a model call.
#[tokio::test]
async fn with_no_adjustable_step_the_model_is_not_asked() {
    let dir = fresh_dir();
    let script = ScriptedLlm::always(Ok(LlmResponse::new(VALID)));
    let app = scripted(&dir, script.clone(), &[]);
    for skill in [26, 33, 49, 256, 452] {
        let form = format!("skill_id={skill}&level=working&years=1");
        let (status, _, location) = send(&app, post("/profile/skill", &form)).await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        assert_eq!(location.as_deref(), Some("/profile"));
    }
    let before = revision_count(&dir);
    let id = revision_id(&read(&app, "/path").await);
    let (status, panel, _) = send(
        &app,
        post_partial("/path/agent", &format!("revision_id={id}")),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        panel.contains("Nothing to change: no open step has a curated transfer from a skill you know, so the model was not asked."),
        "{panel}"
    );
    assert!(!panel.contains(">Apply</button>"));
    assert_eq!(script.calls(), 0);
    assert_unchanged(&dir, before);
}

#[tokio::test]
async fn a_stale_revision_does_not_call_the_model_or_apply() {
    let dir = fresh_dir();
    let script = ScriptedLlm::always(Ok(LlmResponse::new(VALID)));
    let app = scripted(&dir, script.clone(), &[]);
    let (status, panel, _) = send(&app, post_partial("/path/agent", "revision_id=999")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(panel.contains("This page was out of date, so nothing was changed."));
    assert_eq!(script.calls(), 0);
    assert_eq!(revision_count(&dir), 1);

    let (status, page, _) = send(&app, post("/path/agent/apply", "revision_id=999")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        page.matches("This page was out of date, so nothing was changed.")
            .count(),
        1
    );
    assert_eq!(revision_count(&dir), 1);
    assert_eq!(script.calls(), 0);
}

#[tokio::test]
async fn chaos_changes_mode_resets_the_breaker_and_rejects_unknown() {
    let dir = fresh_dir();
    let script = ScriptedLlm::always(Ok(LlmResponse::new(VALID)));
    let app = scripted(
        &dir,
        script.clone(),
        &[(LLM_RETRIES, "0"), (LLM_BREAKER_THRESHOLD, "2")],
    );
    let request = Request::builder()
        .method("POST")
        .uri("/dev/chaos")
        .header("content-type", "application/x-www-form-urlencoded")
        .header("referer", "/profile")
        .body(Body::from("mode=error"))
        .expect("request");
    let (status, _, location) = send(&app, request).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(location.as_deref(), Some("/path"));

    let page = read(&app, "/path").await;
    for mode in ChaosMode::ALL {
        let selected = if mode == ChaosMode::Error {
            " selected"
        } else {
            ""
        };
        let option = format!(
            "<option value=\"{0}\"{selected}>{0}</option>",
            mode.as_str()
        );
        assert!(page.contains(&option), "{option}");
    }
    let id = revision_id(&page);
    for _ in 0..2 {
        let (status, _, _) = send(
            &app,
            post_partial("/path/agent", &format!("revision_id={id}")),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }
    assert_eq!(script.calls(), 0);
    let (status, _, location) = send(&app, post("/dev/chaos", "mode=ok")).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(location.as_deref(), Some("/path"));
    let (status, panel, _) = send(
        &app,
        post_partial("/path/agent", &format!("revision_id={id}")),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(panel.contains(">Apply</button>"));
    assert_eq!(script.calls(), 1);

    let (status, body, _) = send(&app, post("/dev/chaos", "mode=nope")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("Unknown chaos mode."));

    let bare = fresh_dir();
    let app = no_key(&bare);
    let (status, _, location) = send(&app, post("/dev/chaos", "mode=timeout")).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(location.as_deref(), Some("/path"));
    let page = follow(&app, status, location).await;
    assert!(page.contains(NOTICE_NOT_CONFIGURED));
    assert!(!page.contains("Demo controls"));
}

#[tokio::test]
async fn a_bad_coach_form_is_422() {
    let dir = fresh_dir();
    let app = scripted(&dir, ScriptedLlm::always(Ok(LlmResponse::new(VALID))), &[]);
    let (status, body, _) = send(&app, post("/path/agent", "nope=1")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.contains("The form could not be read."));
    assert_eq!(revision_count(&dir), 1);
}

#[tokio::test]
async fn apply_after_the_profile_changes_is_rejected() {
    let dir = fresh_dir();
    let app = scripted(&dir, ScriptedLlm::always(Ok(LlmResponse::new(VALID))), &[]);
    let id = revision_id(&read(&app, "/path").await);
    let (status, panel, _) = send(
        &app,
        post_partial("/path/agent", &format!("revision_id={id}")),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(panel.contains(">Apply</button>"));

    let (status, _, location) = send(&app, post("/profile/skill", "skill_id=26&level=aware")).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(location.as_deref(), Some("/profile"));

    let (status, page, _) = send(
        &app,
        post("/path/agent/apply", &format!("revision_id={id}")),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains("could not be applied"));
    assert_eq!(revision_count(&dir), 1);
}

#[tokio::test]
async fn a_failure_clears_an_earlier_proposal() {
    let dir = fresh_dir();
    let script = ScriptedLlm::steps(vec![Ok(LlmResponse::new(VALID)), Err(LlmError::Timeout)]);
    let app = scripted(
        &dir,
        script,
        &[(LLM_RETRIES, "0"), (LLM_TIMEOUT_MS, "1000")],
    );
    let id = revision_id(&read(&app, "/path").await);
    let (status, panel, _) = send(
        &app,
        post_partial("/path/agent", &format!("revision_id={id}")),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(panel.contains(">Apply</button>"));

    let (status, panel, _) = send(
        &app,
        post_partial("/path/agent", &format!("revision_id={id}")),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(panel.contains("The model call timed out (limit 1 s, 1 try)."));
    assert!(!panel.contains(">Apply</button>"));
    let (status, page, _) = send(
        &app,
        post("/path/agent/apply", &format!("revision_id={id}")),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains("This page was out of date, so nothing was changed."));
    assert_eq!(revision_count(&dir), 1);
}

#[tokio::test]
async fn chaos_bad_ids_names_an_unknown_skill() {
    let dir = fresh_dir();
    let script = ScriptedLlm::always(Ok(LlmResponse::new(VALID)));
    let app = scripted(&dir, script.clone(), &[(LLM_CHAOS, "bad_ids")]);
    let id = revision_id(&read(&app, "/path").await);
    let (status, panel, _) = send(
        &app,
        post_partial("/path/agent", &format!("revision_id={id}")),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        panel.contains("The agent named a skill that is not in the catalog. Nothing was changed.")
    );
    assert!(!panel.contains("The reply was not usable."));
    assert!(!panel.contains(">Apply</button>"));
    assert_eq!(script.calls(), 0);
    assert_eq!(revision_count(&dir), 1);
}

#[tokio::test]
async fn an_extra_wire_field_is_not_an_empty_success() {
    let dir = fresh_dir();
    let body = r#"{"adjustments":[],"note":"extra"}"#;
    let app = scripted(&dir, ScriptedLlm::always(Ok(LlmResponse::new(body))), &[]);
    let id = revision_id(&read(&app, "/path").await);
    let (status, panel, _) = send(
        &app,
        post_partial("/path/agent", &format!("revision_id={id}")),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(panel.contains("The reply was not usable."));
    assert!(!panel.contains("The agent found nothing to change."));
    assert_eq!(revision_count(&dir), 1);
}
