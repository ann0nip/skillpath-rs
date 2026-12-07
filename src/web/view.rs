//! Page models. Templates only see strings and flags.

use super::banner::Status;
use super::error::AppError;
use super::AppState;
use crate::config::ChaosMode;
use crate::domain::{
    apply_adjustments, gap, is_study_day, missed_day_available, next_block, plan_goal,
    render_reason, revision_diff, Action, Catalog, GapItem, Goal, Level, Origin, PlanRevision,
    Profile, Reason, RevisionSource, SkillId, StepChange,
};
use askama::Template;
use axum::http::{header, StatusCode};
use axum::response::{Html, IntoResponse, Redirect, Response};
struct Chrome {
    title: String,
    banner: Option<&'static str>,
    notice: Option<String>,
    demo: Option<DemoControls>,
}

struct DemoControls {
    modes: Vec<DemoMode>,
    hint: &'static str,
}

struct DemoMode {
    value: &'static str,
    selected: &'static str,
}

pub struct TotalLine {
    pub label: String,
    pub minutes: u32,
}

struct GoalChoice {
    id: String,
    name: String,
    selected: bool,
}

struct DayChoice {
    value: u8,
    label: String,
    selected: bool,
}

struct SkillChoice {
    name: String,
}

struct SkillRow {
    id: u32,
    name: String,
    level: String,
    years: String,
    origin: String,
}

struct GapRow {
    name: String,
    detail: String,
    /// The known skill a curated transfer comes from. Empty when there is none.
    head_start: String,
    action: &'static str,
    minutes: u16,
}

struct BlockRow {
    label: String,
    minutes: u16,
    done: bool,
}

struct StepRow {
    id: u32,
    name: String,
    action: &'static str,
    action_label: &'static str,
    minutes: u16,
    reason: String,
    origin: &'static str,
    from_agent: bool,
    kept: bool,
    blocks: Vec<BlockRow>,
}

struct ProposalRow {
    name: String,
    before: &'static str,
    after: &'static str,
    because: String,
    curated: String,
    reason: String,
}

#[derive(Template)]
#[template(path = "totals.html")]
struct TotalsTemplate {
    lines: Vec<TotalLine>,
    saved_minutes: u32,
    agent_saves: Option<u32>,
}

#[derive(Template)]
#[template(path = "diff.html")]
struct DiffTemplate {
    summary: String,
    lines: Vec<String>,
}

#[derive(Template)]
#[template(path = "live.html")]
struct LiveTemplate {
    show_error: bool,
    error: String,
    skills: Vec<SkillRow>,
    options: Vec<SkillChoice>,
    head_start: Vec<GapRow>,
    to_learn: Vec<GapRow>,
    goal_name: String,
}

#[derive(Template)]
#[template(path = "actions.html")]
struct ActionsTemplate {
    started: bool,
    show_cant: bool,
    revision_id: u64,
}

#[derive(Template)]
#[template(path = "profile.html")]
struct ProfileTemplate {
    chrome: Chrome,
    has_profile: bool,
    hint: String,
    live: String,
    has_plan: bool,
    revision_id: u64,
    goals: Vec<GoalChoice>,
    minutes: u16,
    days: Vec<DayChoice>,
    target_date: String,
}

#[derive(Template)]
#[template(path = "today.html")]
struct TodayTemplate {
    chrome: Chrome,
    show_diff: bool,
    diff: String,
    not_study_day: bool,
    has_next: bool,
    next_id: u32,
    next_part: u16,
    next_name: String,
    next_action: String,
    next_block: String,
    next_minutes: u16,
    next_reason: String,
    actions: String,
    remaining: u32,
    eta: String,
}

#[derive(Template)]
#[template(path = "path.html")]
struct PathTemplate {
    chrome: Chrome,
    has_plan: bool,
    agent_panel: String,
    totals: String,
    remaining: u32,
    eta: String,
    show_target: bool,
    target_date: String,
    block_minutes: u16,
    show_diff: bool,
    diff: String,
    steps: Vec<StepRow>,
    revision_id: u64,
}

#[derive(Template)]
#[template(path = "gap.html")]
struct GapTemplate {
    chrome: Chrome,
    has_profile: bool,
    live: String,
    has_plan: bool,
    revision_id: u64,
}

#[derive(Template)]
#[template(path = "progress.html")]
struct ProgressTemplate {
    chrome: Chrome,
    has_plan: bool,
    show_diff: bool,
    diff: String,
    remaining: u32,
    eta: String,
    done: Vec<String>,
    show_next: bool,
    next: String,
    later: Vec<String>,
}

#[derive(Template)]
#[template(path = "message.html")]
struct MessageTemplate {
    chrome: Chrome,
    message: String,
}

#[derive(Template)]
#[template(path = "agent_panel.html")]
struct AgentPanelTemplate {
    revision_id: u64,
    action_seconds: u64,
    show_form: bool,
    show_message: bool,
    message: String,
    show_apply: bool,
    totals: String,
    rows: Vec<ProposalRow>,
}

pub fn home(state: &AppState, notice: Option<&str>) -> Result<Response, AppError> {
    let snap = state.store.current()?;
    if snap.latest().is_some() {
        today_page(state, &snap, notice)
    } else {
        profile_page(state, &snap, "Set up your path", notice)
    }
}

pub fn profile(state: &AppState, notice: Option<&str>) -> Result<Response, AppError> {
    let snap = state.store.current()?;
    profile_page(state, &snap, "Profile", notice)
}

pub fn gap_page(state: &AppState) -> Result<Response, AppError> {
    let snap = state.store.current()?;
    let chrome = chrome(state, "Gap", None);
    let live = match snap.profile {
        Some(_) => render(&live_template(state, &snap, None)?)?,
        None => String::new(),
    };
    let body = render(&GapTemplate {
        chrome,
        has_profile: snap.profile.is_some(),
        live,
        has_plan: snap.latest().is_some(),
        revision_id: snap.latest().map(|revision| revision.id.0).unwrap_or(0),
    })?;
    Ok(page(StatusCode::OK, body))
}

pub fn path_page(state: &AppState, notice: Option<&str>) -> Result<Response, AppError> {
    render_path(state, notice, None)
}

/// The full path page, with a coach message in the panel.
pub fn path_with_coach(
    state: &AppState,
    coach_message: Option<&str>,
) -> Result<Response, AppError> {
    render_path(state, None, coach_message)
}

pub fn agent_fragment(state: &AppState, message: Option<&str>) -> Result<Response, AppError> {
    let snap = state.store.current()?;
    let mut body = panel_html(state, &snap, message)?;
    body.push('\n');
    body.push_str(&status_banner_oob(state));
    Ok(page(StatusCode::OK, body))
}

/// Out-of-band banner so an htmx panel swap updates the status line too.
fn status_banner_oob(state: &AppState) -> String {
    let text = Status::from_stack(&state.llm)
        .map(Status::text)
        .unwrap_or("");
    format!(
        "<p id=\"status-banner\" class=\"banner\" role=\"status\" hx-swap-oob=\"outerHTML\">{text}</p>"
    )
}

fn render_path(
    state: &AppState,
    notice: Option<&str>,
    coach_message: Option<&str>,
) -> Result<Response, AppError> {
    let snap = state.store.current()?;
    let chrome = chrome(state, "Path", notice);
    let diff = diff_html(snap.revisions(), &state.catalog)?;
    let agent_panel = panel_html(state, &snap, coach_message)?;
    let body = match snap.latest() {
        Some(latest) => {
            let profile = snap
                .profile
                .as_ref()
                .ok_or(AppError::Form("Save a profile first."))?;
            let goal = goal_of(state, &latest.goal_id)?;
            let scratch = scratch_minutes(state, profile, goal)?;
            let saved = scratch.saturating_sub(latest.plan.total_minutes);
            let totals = render(&TotalsTemplate {
                lines: vec![
                    TotalLine {
                        label: "From scratch".to_owned(),
                        minutes: scratch,
                    },
                    TotalLine {
                        label: "Your path".to_owned(),
                        minutes: latest.plan.total_minutes,
                    },
                ],
                saved_minutes: saved,
                agent_saves: None,
            })?;
            render(&PathTemplate {
                chrome,
                has_plan: true,
                agent_panel,
                totals,
                remaining: latest.plan.remaining_minutes,
                eta: latest.plan.eta.to_string(),
                show_target: profile.availability.target_date.is_some(),
                target_date: date_text(profile.availability.target_date),
                block_minutes: state.config.block_minutes.get(),
                show_diff: diff.is_some(),
                diff: diff.unwrap_or_default(),
                steps: step_rows(&state.catalog, &latest.plan.steps),
                revision_id: latest.id.0,
            })?
        }
        None => render(&PathTemplate {
            chrome,
            has_plan: false,
            agent_panel,
            totals: String::new(),
            remaining: 0,
            eta: String::new(),
            show_target: false,
            target_date: String::new(),
            block_minutes: state.config.block_minutes.get(),
            show_diff: false,
            diff: String::new(),
            steps: Vec::new(),
            revision_id: 0,
        })?,
    };
    Ok(page(StatusCode::OK, body))
}

pub fn progress_page(state: &AppState) -> Result<Response, AppError> {
    let snap = state.store.current()?;
    let chrome = chrome(state, "Progress", None);
    let diff = diff_html(snap.revisions(), &state.catalog)?;
    let body = match snap.latest() {
        Some(latest) => {
            let (done, next, later) = progress_lists(&state.catalog, latest);
            render(&ProgressTemplate {
                chrome,
                has_plan: true,
                show_diff: diff.is_some(),
                diff: diff.unwrap_or_default(),
                remaining: latest.plan.remaining_minutes,
                eta: latest.plan.eta.to_string(),
                done,
                show_next: next.is_some(),
                next: next.unwrap_or_default(),
                later,
            })?
        }
        None => render(&ProgressTemplate {
            chrome,
            has_plan: false,
            show_diff: false,
            diff: String::new(),
            remaining: 0,
            eta: String::new(),
            done: Vec::new(),
            show_next: false,
            next: String::new(),
            later: Vec::new(),
        })?,
    };
    Ok(page(StatusCode::OK, body))
}

pub fn live(state: &AppState, error: Option<&str>) -> Result<Response, AppError> {
    let status = if error.is_some() {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    let snap = state.store.current()?;
    let body = render(&live_template(state, &snap, error)?)?;
    Ok(page(status, body))
}

pub fn start(state: &AppState) -> Result<Response, AppError> {
    let snap = state.store.current()?;
    let Some(latest) = snap.latest() else {
        return Ok(Redirect::to("/").into_response());
    };
    let body = render(&ActionsTemplate {
        started: true,
        show_cant: can_miss(state, latest, study_days(&snap)),
        revision_id: latest.id.0,
    })?;
    Ok(page(StatusCode::OK, body))
}

pub fn fail(state: &AppState, err: AppError) -> Result<Response, AppError> {
    if err.status().is_server_error() {
        return Err(err);
    }
    let message = err.client_message();
    let chrome = chrome(state, "That did not work", None);
    let body = render(&MessageTemplate { chrome, message })?;
    Ok(page(StatusCode::UNPROCESSABLE_ENTITY, body))
}

fn today_page(
    state: &AppState,
    snap: &super::store::Memory,
    notice: Option<&str>,
) -> Result<Response, AppError> {
    let chrome = chrome(state, "Today", notice);
    let latest = snap.latest().ok_or(AppError::Form("Build a path first."))?;
    let days = study_days(snap);
    let diff = diff_html(snap.revisions(), &state.catalog)?;
    let next = next_block(&latest.plan);
    let actions = render(&ActionsTemplate {
        started: false,
        show_cant: can_miss(state, latest, days),
        revision_id: latest.id.0,
    })?;
    let (
        has_next,
        next_id,
        next_part,
        next_name,
        next_action,
        next_block_label,
        next_minutes,
        next_reason,
    ) = match next {
        Some(next) => (
            true,
            next.step.skill_id.get(),
            next.block.part,
            skill_name(&state.catalog, next.step.skill_id),
            action_label(next.step.action).to_owned(),
            next.block.label(),
            next.block.minutes,
            render_reason(&next.step.reason, &state.catalog),
        ),
        None => (
            false,
            0,
            0,
            String::new(),
            String::new(),
            String::new(),
            0,
            String::new(),
        ),
    };
    let body = render(&TodayTemplate {
        chrome,
        show_diff: diff.is_some(),
        diff: diff.unwrap_or_default(),
        not_study_day: !is_study_day(state.clock.today(), days),
        has_next,
        next_id,
        next_part,
        next_name,
        next_action,
        next_block: next_block_label,
        next_minutes,
        next_reason,
        actions,
        remaining: latest.plan.remaining_minutes,
        eta: latest.plan.eta.to_string(),
    })?;
    Ok(page(StatusCode::OK, body))
}

fn profile_page(
    state: &AppState,
    snap: &super::store::Memory,
    title: &str,
    notice: Option<&str>,
) -> Result<Response, AppError> {
    let chrome = chrome(state, title, notice);
    let has_plan = snap.latest().is_some();
    let revision_id = snap.latest().map(|revision| revision.id.0).unwrap_or(0);
    let (minutes, selected_days, target_date, selected_goal, hint, live) = match snap
        .profile
        .as_ref()
    {
        Some(profile) => {
            let hint = if has_plan {
                "Saving a skill or your availability updates the gap and leaves the plan until you update it."
            } else {
                "Add the skills you already have, then build a path."
            };
            (
                profile.availability.minutes_per_day,
                profile.availability.days_per_week,
                date_text(profile.availability.target_date),
                Some(profile.goal_id.as_str()),
                hint.to_owned(),
                render(&live_template(state, snap, None)?)?,
            )
        }
        None => (60, 5, String::new(), None, String::new(), String::new()),
    };
    let body = render(&ProfileTemplate {
        chrome,
        has_profile: snap.profile.is_some(),
        hint,
        live,
        has_plan,
        revision_id,
        goals: goal_choices(&state.catalog, selected_goal),
        minutes,
        days: day_choices(selected_days),
        target_date,
    })?;
    Ok(page(StatusCode::OK, body))
}

fn live_template(
    state: &AppState,
    snap: &super::store::Memory,
    error: Option<&str>,
) -> Result<LiveTemplate, AppError> {
    let Some(profile) = snap.profile.as_ref() else {
        return Ok(LiveTemplate {
            show_error: true,
            error: error.unwrap_or("Save a profile first.").to_owned(),
            skills: Vec::new(),
            options: skill_choices(&state.catalog),
            head_start: Vec::new(),
            to_learn: Vec::new(),
            goal_name: String::new(),
        });
    };
    let goal = goal_of(state, &profile.goal_id)?;
    let (head_start, to_learn) = gap_rows(state, profile)?;
    Ok(LiveTemplate {
        show_error: error.is_some(),
        error: error.unwrap_or("").to_owned(),
        skills: skill_rows(&state.catalog, profile),
        options: skill_choices(&state.catalog),
        head_start,
        to_learn,
        goal_name: goal.name.clone(),
    })
}

fn study_days(snap: &super::store::Memory) -> u8 {
    snap.profile
        .as_ref()
        .map(|profile| profile.availability.days_per_week)
        .unwrap_or(5)
}

fn can_miss(state: &AppState, latest: &PlanRevision, days_per_week: u8) -> bool {
    missed_day_available(&latest.plan, state.clock.today(), days_per_week)
        && next_block(&latest.plan).is_some()
}

fn scratch_minutes(state: &AppState, profile: &Profile, goal: &Goal) -> Result<u32, AppError> {
    let mut empty = profile.clone();
    empty.skills.clear();
    let plan = plan_goal(
        &empty,
        goal,
        &state.catalog,
        state.config.block_minutes,
        state.clock.today(),
    )?;
    Ok(plan.total_minutes)
}

fn goal_of<'a>(state: &'a AppState, id: &crate::domain::GoalId) -> Result<&'a Goal, AppError> {
    state.catalog.goal(id.as_str()).ok_or(AppError::UnknownGoal)
}

fn step_rows(catalog: &Catalog, steps: &[crate::domain::Step]) -> Vec<StepRow> {
    steps
        .iter()
        .map(|step| StepRow {
            id: step.skill_id.get(),
            name: skill_name(catalog, step.skill_id),
            action: action_slug(step.action),
            action_label: action_label(step.action),
            minutes: step.minutes,
            reason: render_reason(&step.reason, catalog),
            origin: origin_label(step.origin),
            from_agent: step.origin == Origin::Llm,
            kept: step.kept_from_previous_goal,
            blocks: step
                .blocks
                .iter()
                .map(|block| BlockRow {
                    label: block.label(),
                    minutes: block.minutes,
                    done: block.part <= step.done_blocks,
                })
                .collect(),
        })
        .collect()
}

fn progress_lists(
    catalog: &Catalog,
    latest: &PlanRevision,
) -> (Vec<String>, Option<String>, Vec<String>) {
    let next = next_block(&latest.plan);
    let next_id = next.map(|item| item.step.skill_id);
    let next_text = next.map(|item| {
        format!(
            "{} · {} · {}",
            skill_name(catalog, item.step.skill_id),
            action_label(item.step.action),
            item.block.label()
        )
    });
    let mut done = Vec::new();
    let mut later = Vec::new();
    for step in &latest.plan.steps {
        let line = format!(
            "{} · {}",
            skill_name(catalog, step.skill_id),
            action_label(step.action)
        );
        if step.is_done() || step.action == Action::Skip {
            done.push(line);
        } else if Some(step.skill_id) == next_id {
            continue;
        } else {
            later.push(line);
        }
    }
    (done, next_text, later)
}

fn diff_html(revisions: &[PlanRevision], catalog: &Catalog) -> Result<Option<String>, AppError> {
    let Some(latest) = revisions.last() else {
        return Ok(None);
    };
    if !matches!(
        latest.source,
        RevisionSource::Replan | RevisionSource::Agent
    ) {
        return Ok(None);
    }
    let Some(parent_id) = latest.parent else {
        return Ok(None);
    };
    let Some(parent) = revisions.iter().find(|revision| revision.id == parent_id) else {
        return Ok(None);
    };
    let diff = revision_diff(parent, latest);
    let lines = diff
        .changes
        .iter()
        .map(|change| describe_change(change, catalog))
        .collect::<Vec<_>>();
    let summary = format!(
        "Total {} min · ETA {}",
        signed(diff.total_minutes_delta),
        day_phrase(diff.eta_delta_days)
    );
    let lines = if lines.is_empty() { Vec::new() } else { lines };
    Ok(Some(render(&DiffTemplate { summary, lines })?))
}

fn describe_change(change: &StepChange, catalog: &Catalog) -> String {
    match change {
        StepChange::Added {
            skill_id,
            action,
            minutes,
        } => format!(
            "Added {} ({}, {minutes} min)",
            skill_name(catalog, *skill_id),
            action_label(*action)
        ),
        StepChange::Removed {
            skill_id,
            action,
            minutes,
        } => format!(
            "Removed {} ({}, {minutes} min)",
            skill_name(catalog, *skill_id),
            action_label(*action)
        ),
        StepChange::Moved { skill_id, places } => {
            let name = skill_name(catalog, *skill_id);
            if *places < 0 {
                format!("{name} moved {} places earlier", places.unsigned_abs())
            } else {
                format!("{name} moved {places} places later")
            }
        }
        StepChange::ActionChanged {
            skill_id,
            from,
            to,
            minutes_delta,
        } => format!(
            "{} changed from {} to {}, {minutes_delta} min",
            skill_name(catalog, *skill_id),
            action_label(*from),
            action_label(*to)
        ),
    }
}

fn signed(value: i64) -> String {
    if value > 0 {
        format!("+{value}")
    } else {
        value.to_string()
    }
}

fn day_phrase(days: i64) -> String {
    let word = if days.abs() == 1 { "day" } else { "days" };
    format!("{} {word}", signed(days))
}

/// The gap, split into rows with a head start from a known skill and the rest.
/// Action, minutes and the head start come from the rules plan for the current
/// profile, so the gap reads the same as the path an update would build.
fn gap_rows(state: &AppState, profile: &Profile) -> Result<(Vec<GapRow>, Vec<GapRow>), AppError> {
    let goal = goal_of(state, &profile.goal_id)?;
    let gap = gap(profile, goal, &state.catalog)?;
    let plan = plan_goal(
        profile,
        goal,
        &state.catalog,
        state.config.block_minutes,
        state.clock.today(),
    )?;
    let mut rows: Vec<_> = gap
        .skills
        .iter()
        .map(|item| {
            // The plan covers every gap skill, so a missing step is not expected.
            let step = plan
                .steps
                .iter()
                .find(|step| step.skill_id == item.skill_id);
            GapRow {
                name: skill_name(&state.catalog, item.skill_id),
                detail: gap_detail(item),
                head_start: step
                    .and_then(|step| transfer_source(&step.reason))
                    .map(|from| skill_name(&state.catalog, from))
                    .unwrap_or_default(),
                action: step.map_or("Learn", |step| action_label(step.action)),
                minutes: step.map_or(0, |step| step.minutes),
            }
        })
        .collect();
    rows.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(rows.into_iter().partition(|row| !row.head_start.is_empty()))
}

fn transfer_source(reason: &Reason) -> Option<SkillId> {
    match reason {
        Reason::FullTransfer { from, .. } | Reason::PartialTransfer { from, .. } => Some(*from),
        _ => None,
    }
}

fn gap_detail(item: &GapItem) -> String {
    let current = level_label(item.current);
    match item.required {
        Some(required) => format!("{current} now, needs {}", level_label(required)),
        None => format!("{current} now, needed as a prerequisite"),
    }
}

fn skill_rows(catalog: &Catalog, profile: &Profile) -> Vec<SkillRow> {
    let mut rows: Vec<_> = profile
        .skills
        .iter()
        .map(|skill| SkillRow {
            id: skill.skill_id.get(),
            name: skill_name(catalog, skill.skill_id),
            level: level_label(skill.level).to_owned(),
            years: skill
                .years
                .map(|years| years.to_string())
                .unwrap_or_default(),
            origin: origin_label(skill.origin).to_owned(),
        })
        .collect();
    rows.sort_by(|left, right| left.name.cmp(&right.name));
    rows
}

/// The picker fills in the name; the form looks it up in the catalog.
/// `skills()` is in id order and the sort is stable, so equal names keep it.
fn skill_choices(catalog: &Catalog) -> Vec<SkillChoice> {
    let mut options: Vec<_> = catalog
        .skills()
        .into_iter()
        .map(|(_, name)| SkillChoice {
            name: name.to_owned(),
        })
        .collect();
    options.sort_by(|left, right| left.name.cmp(&right.name));
    options
}

fn goal_choices(catalog: &Catalog, selected: Option<&str>) -> Vec<GoalChoice> {
    let selected = selected.unwrap_or("rust-backend");
    catalog
        .goals()
        .iter()
        .map(|goal| GoalChoice {
            id: goal.id.as_str().to_owned(),
            name: goal.name.clone(),
            selected: goal.id.as_str() == selected,
        })
        .collect()
}

fn day_choices(selected: u8) -> Vec<DayChoice> {
    (1..=7)
        .map(|value| DayChoice {
            value,
            label: day_label(value),
            selected: value == selected,
        })
        .collect()
}

fn day_label(days: u8) -> String {
    let end = match days {
        1 => "Monday",
        2 => "Tuesday",
        3 => "Wednesday",
        4 => "Thursday",
        5 => "Friday",
        6 => "Saturday",
        _ => "Sunday",
    };
    if days == 1 {
        "1 — Monday".to_owned()
    } else if days == 7 {
        "7 — every day".to_owned()
    } else {
        format!("{days} — Monday through {end}")
    }
}

fn skill_name(catalog: &Catalog, id: SkillId) -> String {
    catalog.skill_name(id).unwrap_or("Unknown skill").to_owned()
}

fn level_label(level: Level) -> &'static str {
    match level {
        Level::None => "None",
        Level::Aware => "Aware",
        Level::Working => "Working",
        Level::Fluent => "Fluent",
    }
}

fn action_label(action: Action) -> &'static str {
    match action {
        Action::Skip => "Skip",
        Action::Review => "Review",
        Action::Learn => "Learn",
    }
}

fn action_slug(action: Action) -> &'static str {
    match action {
        Action::Skip => "skip",
        Action::Review => "review",
        Action::Learn => "learn",
    }
}

fn origin_label(origin: Origin) -> &'static str {
    match origin {
        Origin::User => "User",
        Origin::Rules => "Rules",
        Origin::Llm => "LLM",
    }
}

fn date_text(date: Option<chrono::NaiveDate>) -> String {
    date.map(|date| date.to_string()).unwrap_or_default()
}

fn chrome(state: &AppState, title: &str, notice: Option<&str>) -> Chrome {
    Chrome {
        title: title.to_owned(),
        banner: Status::from_stack(&state.llm).map(Status::text),
        notice: notice.map(str::to_owned),
        demo: demo_controls(state),
    }
}

fn demo_controls(state: &AppState) -> Option<DemoControls> {
    if !state.config.llm.is_configured() {
        return None;
    }
    let current = state.llm.chaos();
    let modes = [
        "ok",
        "timeout",
        "error",
        "garbage",
        "bad_ids",
        "slow",
        "unauthorized",
    ]
    .into_iter()
    .map(|value| DemoMode {
        value,
        selected: if value.parse::<ChaosMode>() == Ok(current) {
            " selected"
        } else {
            ""
        },
    })
    .collect();
    Some(DemoControls {
        modes,
        hint: "With the defaults, slow hits the per-call timeout at about 30 s. For a short demo, set LLM_ACTION_TIMEOUT_MS=8000 and keep LLM_TIMEOUT_MS larger, then remove the cap: a real coach reply can need more than 8 s.",
    })
}

/// The coach panel for `snap`. Callers pass the snapshot they already read, so
/// one page shows one state of the store.
fn panel_html(
    state: &AppState,
    snap: &super::store::Memory,
    message: Option<&str>,
) -> Result<String, AppError> {
    let action_seconds = state.config.llm.action_timeout.as_secs();
    let Some(latest) = snap.latest() else {
        return render(&AgentPanelTemplate {
            revision_id: 0,
            action_seconds,
            show_form: false,
            show_message: message.is_some(),
            message: message.unwrap_or("").to_owned(),
            show_apply: false,
            totals: String::new(),
            rows: Vec::new(),
        });
    };
    let stored = state.stored_proposal()?;
    let proposal =
        stored.filter(|item| item.revision_id == latest.id.0 && !item.adjustments.is_empty());
    let (show_apply, totals, rows) = match (proposal, snap.profile.as_ref()) {
        (Some(proposal), Some(profile)) => preview(state, latest, profile, &proposal.adjustments)?,
        _ => (false, String::new(), Vec::new()),
    };
    render(&AgentPanelTemplate {
        revision_id: latest.id.0,
        action_seconds,
        show_form: true,
        show_message: message.is_some(),
        message: message.unwrap_or("").to_owned(),
        show_apply,
        totals,
        rows,
    })
}

fn preview(
    state: &AppState,
    latest: &PlanRevision,
    profile: &Profile,
    adjustments: &[crate::domain::Adjustment],
) -> Result<(bool, String, Vec<ProposalRow>), AppError> {
    let revised = match apply_adjustments(
        latest,
        profile,
        adjustments,
        &state.catalog,
        state.config.block_minutes,
        state.clock.as_ref(),
    ) {
        Ok(revision) => revision,
        Err(_) => return Ok((false, String::new(), Vec::new())),
    };
    let goal = goal_of(state, &latest.goal_id)?;
    let scratch = scratch_minutes(state, profile, goal)?;
    let rules_total = latest.plan.total_minutes;
    let agent_total = revised.plan.total_minutes;
    let totals = render(&TotalsTemplate {
        lines: vec![
            TotalLine {
                label: "From scratch".to_owned(),
                minutes: scratch,
            },
            TotalLine {
                label: "Your path".to_owned(),
                minutes: rules_total,
            },
            TotalLine {
                label: "With the agent".to_owned(),
                minutes: agent_total,
            },
        ],
        saved_minutes: scratch.saturating_sub(rules_total),
        agent_saves: Some(rules_total.saturating_sub(agent_total)),
    })?;
    let rows = adjustments
        .iter()
        .map(|adjustment| {
            let before = latest
                .plan
                .steps
                .iter()
                .find(|step| step.skill_id == adjustment.skill_id)
                .map(|step| action_label(step.action))
                .unwrap_or("Learn");
            ProposalRow {
                name: skill_name(&state.catalog, adjustment.skill_id),
                before,
                after: action_label(adjustment.action),
                because: skill_name(&state.catalog, adjustment.because),
                curated: curated_transfer(&state.catalog, adjustment.skill_id, adjustment.because),
                reason: adjustment.reason.trim().to_owned(),
            }
        })
        .collect();
    Ok((true, totals, rows))
}

fn curated_transfer(catalog: &Catalog, skill: SkillId, because: SkillId) -> String {
    catalog
        .meta(skill)
        .and_then(|meta| {
            meta.transfers_from
                .iter()
                .find(|transfer| transfer.from == because)
                .map(|transfer| transfer.why.clone())
        })
        .unwrap_or_default()
}

fn render(template: &impl Template) -> Result<String, AppError> {
    template.render().map_err(|_| {
        // The renderer names the template file. Log the kind only.
        tracing::error!(kind = "template", "the page could not be rendered");
        AppError::Render
    })
}

fn page(status: StatusCode, body: String) -> Response {
    (status, [(header::CACHE_CONTROL, "no-store")], Html(body)).into_response()
}
