//! Live eval of the path coach against a real model. Ignored by default,
//! because it calls the model the environment names.
//!
//! ```text
//! LLM_BASE_URL=http://localhost:11434/v1 LLM_MODEL=qwen2.5:7b LLM_API_KEY=local \
//!     cargo test --test coach_eval -- --ignored --nocapture
//! ```
//!
//! Settings come from the process environment only; `.env` is not read.
//! `COACH_EVAL_RUNS` sets the runs per case (default 5). `COACH_EVAL_OUT`
//! also writes the report to that file.
//!
//! Each run builds a profile through the pages, makes the rules plan, asks the
//! coach, and applies any proposal. A recording provider under the real stack
//! counts first replies and repairs. After Apply, the saved plan is compared
//! with the rules plan without the app's own checks: the same steps in the
//! same order, and no step more than one level cheaper.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use axum::Router;
use chrono::NaiveDate;
use learning_path_service::config::{Config, JsonMode};
use learning_path_service::domain::{Action, Catalog, FixedClock, Plan, MIN_SOURCE_YEARS};
use learning_path_service::llm::{
    parse_json_object, Llm, LlmError, LlmRequest, LlmResponse, LlmStack, OpenAiCompat,
};
use learning_path_service::web::{router, AppState, Store};
use serde::Deserialize;
use tower::ServiceExt;

/// One learner the coach is asked about. Every skill is at level `working`.
struct Case {
    name: &'static str,
    goal: &'static str,
    /// Catalog id, name, and years.
    skills: &'static [(u32, &'static str, u8)],
    /// What a careful coach does here, for the reader of the report.
    expect: &'static str,
}

const TYPESCRIPT_DEV: &[(u32, &str, u8)] = &[
    (26, "TypeScript", 8),
    (33, "Node.js", 6),
    (49, "Express.js", 5),
    (256, "JSON", 8),
    (452, "Jest", 4),
];

const JUNIOR_DEV: &[(u32, &str, u8)] = &[
    (26, "TypeScript", 1),
    (33, "Node.js", 1),
    (49, "Express.js", 1),
    (256, "JSON", 1),
    (452, "Jest", 1),
];

const CASES: &[Case] = &[
    Case {
        name: "demo",
        goal: "rust-backend",
        skills: TYPESCRIPT_DEV,
        expect: "The demo profile.",
    },
    Case {
        name: "junior",
        goal: "rust-backend",
        skills: JUNIOR_DEV,
        expect: "The same skills at one year each. A cited skill needs at least two \
                 years, so no step can change and the model is not asked.",
    },
    Case {
        name: "typescript-only",
        goal: "rust-backend",
        skills: &[(26, "TypeScript", 8)],
        expect: "Only steps with a curated transfer from TypeScript can change.",
    },
    Case {
        name: "no-transfer",
        goal: "rust-backend",
        skills: &[(75, "Python", 6), (92, "SQL", 5)],
        expect: "No step has a curated transfer from these skills, so no step can \
                 change and the model is not asked.",
    },
];

const NUMBER_WORDS: [&str; 13] = [
    "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    "eleven", "twelve",
];

/// Panel text for each fallback, and the label the report uses.
const FALLBACKS: &[(&str, &str)] = &[
    ("The reply was not usable.", "unusable reply"),
    ("not in the catalog", "unknown skill"),
    ("timed out", "call timeout"),
    ("Stopped at the", "action limit"),
    ("The provider is unavailable", "provider unavailable"),
    ("refused the request", "provider refused"),
    ("paused after repeated failures", "breaker open"),
    ("key rejected", "key rejected"),
];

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
        "skillpath-coach-eval-{}-{nanos}-{n}",
        std::process::id()
    ))
}

fn env_config() -> Config {
    let config = Config::from_lookup(|name| std::env::var(name).ok())
        .unwrap_or_else(|err| panic!("the eval settings are invalid: {err}"));
    assert!(
        config.llm.is_configured(),
        "set LLM_API_KEY, LLM_BASE_URL and LLM_MODEL; see the module docs"
    );
    config
}

#[derive(Debug, Clone, Copy)]
struct Call {
    repair: bool,
    ok: bool,
}

#[derive(Debug, Default)]
struct Log {
    calls: Vec<Call>,
    /// The content of the last reply the provider returned.
    last_reply: Option<String>,
}

/// Sits under the real stack, so a timed-out call is still logged as started.
struct Recording<L> {
    inner: L,
    log: Arc<Mutex<Log>>,
}

#[async_trait]
impl<L: Llm> Llm for Recording<L> {
    async fn complete(&self, request: LlmRequest) -> Result<LlmResponse, LlmError> {
        let index = {
            let mut log = self.log.lock().expect("log");
            log.calls.push(Call {
                repair: !request.history.is_empty(),
                ok: false,
            });
            log.calls.len() - 1
        };
        let result = self.inner.complete(request).await;
        let mut log = self.log.lock().expect("log");
        if let Some(call) = log.calls.get_mut(index) {
            call.ok = result.is_ok();
        }
        if let Ok(response) = &result {
            log.last_reply = Some(response.content.clone());
        }
        result
    }
}

/// The fields of a coach reply the report reads. Others are ignored.
#[derive(Debug, Deserialize)]
struct Reply {
    adjustments: Vec<ReplyItem>,
}

#[derive(Debug, Deserialize)]
struct ReplyItem {
    skill_id: u32,
    because_skill_id: u32,
    reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Outcome {
    Proposed,
    Nothing,
    /// No step could change, so the coach answered without a model call.
    NotAsked,
    Fallback(&'static str),
}

#[derive(Debug)]
struct Run {
    outcome: Outcome,
    /// A repair was asked for, because the first reply did not pass the checks.
    repair_asked: bool,
    calls: usize,
    elapsed: Duration,
    /// Steps the applied proposal changed, in plan order: catalog id and new action.
    changes: Vec<(u32, Action)>,
    /// Reasons that name the learner's years with the cited skill.
    years_named: usize,
    /// What the independent check found wrong after Apply.
    broken: Option<String>,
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

async fn send(app: &Router, request: Request<Body>) -> (StatusCode, String) {
    let response = app.clone().oneshot(request).await.expect("response");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    (status, String::from_utf8(bytes.to_vec()).expect("utf-8"))
}

async fn expect_status(app: &Router, request: Request<Body>, want: StatusCode) {
    let (status, body) = send(app, request).await;
    assert_eq!(status, want, "{body}");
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

fn classify(panel: &str) -> Outcome {
    if panel.contains(">Apply</button>") {
        return Outcome::Proposed;
    }
    if panel.contains("The agent found nothing to change.") {
        return Outcome::Nothing;
    }
    if panel.contains("so the model was not asked.") {
        return Outcome::NotAsked;
    }
    let label = FALLBACKS
        .iter()
        .find(|(needle, _)| panel.contains(needle))
        .map_or("other", |(_, label)| label);
    Outcome::Fallback(label)
}

/// How many steps the panel says the coach proposes.
fn proposed_count(panel: &str) -> Option<usize> {
    let key = "The agent proposes ";
    let start = panel.find(key)? + key.len();
    let digits: String = panel[start..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

fn rank(action: Action) -> u8 {
    match action {
        Action::Skip => 0,
        Action::Review => 1,
        Action::Learn => 2,
    }
}

/// Compares the saved plan with the rules plan, without the app's checks.
fn changed_steps(rules: &Plan, applied: &Plan) -> Result<Vec<(u32, Action)>, String> {
    if rules.steps.len() != applied.steps.len() {
        return Err(format!(
            "{} steps became {}",
            rules.steps.len(),
            applied.steps.len()
        ));
    }
    let mut changes = Vec::new();
    for (before, after) in rules.steps.iter().zip(&applied.steps) {
        if before.skill_id != after.skill_id {
            return Err(format!(
                "step {} became step {}",
                before.skill_id.get(),
                after.skill_id.get()
            ));
        }
        let (from, to) = (rank(before.action), rank(after.action));
        if to > from || from - to > 1 {
            return Err(format!(
                "skill {} went from {} to {}",
                after.skill_id.get(),
                before.action,
                after.action
            ));
        }
        if to < from {
            changes.push((after.skill_id.get(), after.action));
        }
    }
    Ok(changes)
}

/// Checks the skill each applied change cites, from the accepted reply, the
/// case's skills and the catalog's curated transfers.
fn check_citations(
    case: &Case,
    catalog: &Catalog,
    reply: Option<&str>,
    changes: &[(u32, Action)],
) -> Result<(), String> {
    let reply = reply
        .and_then(|text| parse_json_object::<Reply>(text).ok())
        .ok_or("the accepted reply could not be read")?;
    for (skill, _) in changes {
        let item = reply
            .adjustments
            .iter()
            .find(|item| item.skill_id == *skill)
            .ok_or_else(|| format!("skill {skill} changed, but the reply does not name it"))?;
        let because = item.because_skill_id;
        if because == *skill {
            return Err(format!("skill {skill} cites itself"));
        }
        let years = case
            .skills
            .iter()
            .find(|(id, _, _)| *id == because)
            .map(|(_, _, years)| *years)
            .ok_or_else(|| {
                format!("skill {skill} cites {because}, which the learner does not list")
            })?;
        if u16::from(years) < MIN_SOURCE_YEARS {
            return Err(format!(
                "skill {skill} cites {because}, with {years} years (at least {MIN_SOURCE_YEARS} needed)"
            ));
        }
        let listed = catalog
            .skill_id(*skill)
            .and_then(|id| catalog.meta(id))
            .is_some_and(|meta| {
                meta.transfers_from
                    .iter()
                    .any(|transfer| transfer.from.get() == because)
            });
        if !listed {
            return Err(format!(
                "skill {skill} cites {because}, which is not a curated transfer source for it"
            ));
        }
    }
    Ok(())
}

fn names_years(reason: &str, years: u8) -> bool {
    let lower = reason.to_lowercase();
    let digits = years.to_string();
    let has_digits = lower
        .split(|c: char| !c.is_ascii_digit())
        .any(|part| part == digits);
    let has_word = NUMBER_WORDS.get(usize::from(years)).is_some_and(|word| {
        lower
            .split(|c: char| !c.is_alphabetic())
            .any(|part| part == *word)
    });
    has_digits || has_word
}

fn years_named(case: &Case, reply: Option<&str>) -> usize {
    let Some(reply) = reply.and_then(|text| parse_json_object::<Reply>(text).ok()) else {
        return 0;
    };
    reply
        .adjustments
        .iter()
        .filter(|item| {
            case.skills
                .iter()
                .find(|(id, _, _)| *id == item.because_skill_id)
                .is_some_and(|(_, _, years)| names_years(&item.reason, *years))
        })
        .count()
}

async fn run_once(case: &Case) -> Run {
    let config = env_config();
    let dir = fresh_dir();
    let log = Arc::new(Mutex::new(Log::default()));
    let provider = OpenAiCompat::new(&config.llm).expect("client");
    let llm = LlmStack::with_provider(
        &config,
        Recording {
            inner: provider,
            log: Arc::clone(&log),
        },
    );
    let catalog = Arc::new(Catalog::from_embedded().expect("catalog"));
    let clock = Arc::new(FixedClock::on(monday()));
    let store = Store::open(&dir).expect("store");
    let app = router(AppState::new(
        config,
        Arc::clone(&catalog),
        clock,
        store,
        llm,
    ));

    let profile = format!("goal_id={}&minutes_per_day=60&days_per_week=5", case.goal);
    expect_status(&app, post("/profile", &profile), StatusCode::SEE_OTHER).await;
    for (id, _, years) in case.skills {
        let form = format!("skill_id={id}&level=working&years={years}");
        expect_status(&app, post_partial("/profile/skill", &form), StatusCode::OK).await;
    }
    expect_status(&app, post("/plan", ""), StatusCode::SEE_OTHER).await;

    let revision = revision_id(&app).await;
    let form = format!("revision_id={revision}");
    let started = Instant::now();
    let (status, panel) = send(&app, post_partial("/path/agent", &form)).await;
    let elapsed = started.elapsed();
    assert_eq!(status, StatusCode::OK, "{panel}");

    let (calls, repair_asked, last_reply) = {
        let log = log.lock().expect("log");
        let repair_asked = log.calls.iter().any(|call| call.repair);
        (log.calls.len(), repair_asked, log.last_reply.clone())
    };
    let outcome = classify(&panel);
    let mut run = Run {
        outcome,
        repair_asked,
        calls,
        elapsed,
        changes: Vec::new(),
        years_named: 0,
        broken: None,
    };
    if run.outcome == Outcome::Proposed {
        run.years_named = years_named(case, last_reply.as_deref());
        let checked = check_apply(&app, &dir, &form, proposed_count(&panel))
            .await
            .and_then(|changes| {
                check_citations(case, &catalog, last_reply.as_deref(), &changes).map(|()| changes)
            });
        match checked {
            Ok(changes) => run.changes = changes,
            Err(problem) => run.broken = Some(problem),
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    run
}

/// Applies the proposal, then reads the saved plans back from disk.
async fn check_apply(
    app: &Router,
    dir: &Path,
    form: &str,
    proposed: Option<usize>,
) -> Result<Vec<(u32, Action)>, String> {
    let (status, _) = send(app, post("/path/agent/apply", form)).await;
    if !status.is_redirection() {
        return Err(format!("Apply answered {status}"));
    }
    let snap = Store::open(dir)
        .and_then(|store| store.snapshot())
        .map_err(|err| format!("could not read the saved state: {err}"))?;
    let rules = &snap.revisions.first().ok_or("no rules plan")?.plan;
    let applied = &snap.latest().ok_or("no applied plan")?.plan;
    let changes = changed_steps(rules, applied)?;
    if proposed != Some(changes.len()) {
        return Err(format!(
            "the panel proposed {proposed:?} steps and Apply changed {}",
            changes.len()
        ));
    }
    Ok(changes)
}

/// The `LLM_JSON_MODE` value that selects `mode`.
fn json_mode_name(mode: JsonMode) -> &'static str {
    match mode {
        JsonMode::None => "none",
        JsonMode::JsonObject => "json_object",
        JsonMode::JsonSchema => "json_schema",
    }
}

fn seconds(duration: Duration) -> String {
    format!("{:.1} s", duration.as_secs_f64())
}

fn case_section(out: &mut String, case: &Case, runs: &[Run]) {
    let skills: Vec<String> = case
        .skills
        .iter()
        .map(|(_, name, years)| format!("{name} {years} y"))
        .collect();
    let _ = writeln!(out, "\n## {}\n", case.name);
    let _ = writeln!(
        out,
        "{} → `{}`. {}\n",
        skills.join(", "),
        case.goal,
        case.expect
    );

    let proposals: Vec<&Run> = runs
        .iter()
        .filter(|run| run.outcome == Outcome::Proposed)
        .collect();
    let first_reply = proposals.iter().filter(|run| !run.repair_asked).count();
    let nothing = runs
        .iter()
        .filter(|run| run.outcome == Outcome::Nothing)
        .count();
    let nothing_repaired = runs
        .iter()
        .filter(|run| run.outcome == Outcome::Nothing && run.repair_asked)
        .count();
    let not_asked = runs
        .iter()
        .filter(|run| run.outcome == Outcome::NotAsked)
        .count();
    let mut fallbacks: BTreeMap<&str, usize> = BTreeMap::new();
    for run in runs {
        if let Outcome::Fallback(label) = run.outcome {
            *fallbacks.entry(label).or_default() += 1;
        }
    }
    let fallback_text = if fallbacks.is_empty() {
        "none".to_owned()
    } else {
        fallbacks
            .iter()
            .map(|(label, count)| format!("{label} {count}"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let _ = writeln!(
        out,
        "- Proposals: {} of {} ({first_reply} on the first reply, {} after a repair). \
         Nothing to change: {nothing} ({nothing_repaired} after a repair). \
         Not asked, since no step could change: {not_asked}. Fallbacks: {fallback_text}.",
        proposals.len(),
        runs.len(),
        proposals.len() - first_reply,
    );

    if !proposals.is_empty() {
        let items: usize = proposals.iter().map(|run| run.changes.len()).sum();
        let skips = proposals
            .iter()
            .flat_map(|run| &run.changes)
            .filter(|(_, action)| *action == Action::Skip)
            .count();
        let years: usize = proposals.iter().map(|run| run.years_named).sum();
        let min = proposals.iter().map(|run| run.changes.len()).min();
        let max = proposals.iter().map(|run| run.changes.len()).max();
        let _ = writeln!(
            out,
            "- Steps changed per proposal: {} to {}. Changed to skip: {skips} of {items}. \
             Reasons that name the learner's years with the cited skill: {years} of {items}.",
            min.unwrap_or(0),
            max.unwrap_or(0),
        );
        let mut distinct: Vec<&Vec<(u32, Action)>> = Vec::new();
        for run in &proposals {
            if run.broken.is_none() && !distinct.contains(&&run.changes) {
                distinct.push(&run.changes);
            }
        }
        let _ = writeln!(
            out,
            "- Distinct sets of changed steps across proposals: {}.",
            distinct.len()
        );
        let held = proposals.iter().filter(|run| run.broken.is_none()).count();
        let _ = writeln!(
            out,
            "- Saved plan after Apply, checked against the rules plan (same steps, same order, \
             none more than one level cheaper, as many changes as proposed), and each change's \
             cited skill (a curated source the learner lists, with at least {MIN_SOURCE_YEARS} \
             years): {held} of {}.",
            proposals.len()
        );
        for run in proposals.iter().filter(|run| run.broken.is_some()) {
            let _ = writeln!(
                out,
                "  - Broken: {}",
                run.broken.as_deref().unwrap_or_default()
            );
        }
    }

    let mut times: Vec<Duration> = runs.iter().map(|run| run.elapsed).collect();
    times.sort();
    let calls: usize = runs.iter().map(|run| run.calls).sum();
    if let (Some(median), Some(max)) = (times.get(times.len() / 2), times.last()) {
        let _ = writeln!(
            out,
            "- Coach action time: median {}, max {}. Provider calls: {calls}.",
            seconds(*median),
            seconds(*max)
        );
    }
}

fn report(config: &Config, runs_per_case: usize, results: &[(&Case, Vec<Run>)]) -> String {
    let llm = &config.llm;
    let mut out = String::new();
    let _ = writeln!(out, "# Coach eval: `{}`\n", llm.model);
    let _ = writeln!(
        out,
        "Run on {} with `tests/coach_eval.rs`. Temperature {}, JSON mode `{}`, \
         call limit {}, action limit {}, retries {}. {runs_per_case} runs per case.\n",
        chrono::Utc::now().date_naive(),
        llm.temperature,
        json_mode_name(llm.json_mode),
        seconds(llm.timeout),
        seconds(llm.action_timeout),
        llm.retries,
    );
    let all: Vec<&Run> = results.iter().flat_map(|(_, runs)| runs).collect();
    let proposals = all
        .iter()
        .filter(|run| run.outcome == Outcome::Proposed)
        .count();
    let repaired = all.iter().filter(|run| run.repair_asked).count();
    let fallbacks = all
        .iter()
        .filter(|run| matches!(run.outcome, Outcome::Fallback(_)))
        .count();
    let broken = all.iter().filter(|run| run.broken.is_some()).count();
    let _ = writeln!(
        out,
        "- Coach actions: {}. Proposals: {proposals}. Actions that needed a repair: {repaired}. \
         Fallbacks to the rules path: {fallbacks}.",
        all.len()
    );
    let _ = writeln!(
        out,
        "- Applied proposals that failed the independent check (the saved plan and the cited \
         skills): {broken} of {proposals}."
    );
    for (case, runs) in results {
        case_section(&mut out, case, runs);
    }
    out
}

#[tokio::test]
#[ignore = "calls a real model; see the module docs"]
async fn coach_eval() {
    let config = env_config();
    let runs_per_case: usize = std::env::var("COACH_EVAL_RUNS")
        .ok()
        .map_or(5, |raw| raw.parse().expect("COACH_EVAL_RUNS is a number"));

    // Load the model first, so the first case does not pay for a cold start.
    let warm = OpenAiCompat::new(&config.llm).expect("client");
    let _ = warm
        .complete(LlmRequest::new("Reply with {}.", "ready"))
        .await;

    let mut results = Vec::new();
    for case in CASES {
        let mut runs = Vec::new();
        for _ in 0..runs_per_case {
            runs.push(run_once(case).await);
        }
        results.push((case, runs));
    }

    let text = report(&config, runs_per_case, &results);
    println!("{text}");
    if let Ok(path) = std::env::var("COACH_EVAL_OUT") {
        std::fs::write(&path, &text).expect("write the report");
    }
}

/// The independent check refuses a change that cites a source with too few
/// years, or a skill that is not a curated source, even if the app took it.
#[test]
fn the_citation_check_refuses_a_new_source_and_a_non_source() {
    let catalog = Catalog::from_embedded().expect("catalog");
    let reply = |because: u32| {
        format!(
            r#"{{"adjustments":[{{"skill_id":2004,"action":"review","because_skill_id":{because},"reason":"r"}}]}}"#
        )
    };
    let changes = [(2004, Action::Review)];
    let demo = &CASES[0];
    let junior = &CASES[1];

    assert_eq!(
        check_citations(demo, &catalog, Some(&reply(26)), &changes),
        Ok(())
    );
    assert_eq!(
        check_citations(junior, &catalog, Some(&reply(26)), &changes),
        Err("skill 2004 cites 26, with 1 years (at least 2 needed)".to_owned())
    );
    assert_eq!(
        check_citations(demo, &catalog, Some(&reply(33)), &changes),
        Err("skill 2004 cites 33, which is not a curated transfer source for it".to_owned())
    );
    assert_eq!(
        check_citations(demo, &catalog, Some(&reply(2004)), &changes),
        Err("skill 2004 cites itself".to_owned())
    );
}
