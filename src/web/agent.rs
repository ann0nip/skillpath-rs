//! Path coach. The rules path is already on the page. The model may only
//! cheapen a step that has a curated transfer, and nothing changes until Apply.

use super::banner::STALE_NOTICE;
use super::error::AppError;
use super::AppState;
use crate::domain::{
    apply_adjustments, can_justify, check_adjustments, Action, Adjustment, AdjustmentProblem,
    Catalog, Level, Origin, Plan, Profile, SkillId, SkillMeta, Strength, MIN_SOURCE_YEARS,
};
use crate::llm::{
    clip, run_task_within, AdviceFailure, AdviceOrigin, ProposalValidator, RepairIssue, Task,
    TaskLimits,
};
use serde::Deserialize;
use std::fmt::Write;
use std::sync::Arc;

const LIST_CAP: usize = 12;
const NOTE_CAP: usize = 120;

/// Shown when no step could change, so the model is not called.
const NOT_ASKED: &str =
    "Nothing to change: no open step has a curated transfer from a skill you know, so the model was not asked.";

const SYSTEM: &str = r#"You are a path coach. Reply with one JSON object only, no markdown.
{"adjustments":[{"skill_id":1,"action":"review","because_skill_id":2,"reason":"why"}]}
action is the new action: "review" or "skip".
Make a step exactly one level cheaper: learn becomes review, or review becomes skip. Never learn to skip. Do not add steps. Do not reorder.
Only change a step that has a curated transfer from a skill the learner already knows. Cite that source skill as because_skill_id.
When the profile gives years for that source skill, it needs at least {min_years} years.
reason is one sentence, at most 200 characters.
Write reason in your own words about this learner: name their years with the cited skill and why that is enough. Do not copy the transfer note.
If nothing is justified, reply {"adjustments":[]}."#;

/// What the model must return. No default: a missing list is a bad reply.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AgentReply {
    pub adjustments: Vec<WireAdjustment>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WireAdjustment {
    pub skill_id: u32,
    pub action: Action,
    pub because_skill_id: u32,
    pub reason: String,
}

#[derive(Debug, Clone)]
pub(crate) struct Proposal {
    pub revision_id: u64,
    pub adjustments: Vec<Adjustment>,
}

#[derive(Debug, Clone)]
pub(super) struct CoachOutcome {
    pub message: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct ChaosForm {
    pub mode: String,
}

pub(super) enum AgentApply {
    Applied,
    Stale,
    Rejected,
}

struct CoachCheck {
    catalog: Arc<Catalog>,
    profile: Profile,
    plan: Plan,
}

impl ProposalValidator<AgentReply> for CoachCheck {
    fn validate(&self, proposal: &AgentReply) -> Result<(), Vec<RepairIssue>> {
        adjustments_from(&self.catalog, &self.profile, &self.plan, proposal).map(|_| ())
    }
}

pub(super) async fn review(state: &AppState, revision_id: u64) -> Result<CoachOutcome, AppError> {
    let snap = state.store.current()?;
    let Some(latest) = snap.latest() else {
        return Ok(stale());
    };
    if latest.id.0 != revision_id {
        return Ok(stale());
    }
    let Some(profile) = snap.profile.as_ref() else {
        return Err(AppError::Form("Save a profile first."));
    };
    if !has_adjustable_step(&state.catalog, profile, &latest.plan) {
        state.store_proposal(None)?;
        return Ok(CoachOutcome {
            message: Some(NOT_ASKED.to_owned()),
        });
    }
    let task = coach_task(&state.catalog, profile, &latest.plan);
    let limits = TaskLimits {
        overall: state.config.llm.action_timeout,
        call_timeout: state.config.llm.timeout,
        tries: state.config.llm.retries.saturating_add(1),
    };
    let check = CoachCheck {
        catalog: Arc::clone(&state.catalog),
        profile: profile.clone(),
        plan: latest.plan.clone(),
    };
    let advice = run_task_within(state.llm.llm(), &check, task, limits).await;
    if advice.origin != AdviceOrigin::Llm || advice.degraded {
        state.store_proposal(None)?;
        let message = advice
            .failure
            .as_ref()
            .map(AdviceFailure::notice)
            .or_else(|| advice.notice.map(str::to_owned))
            .unwrap_or_else(|| crate::llm::NOTICE_DEGRADED.to_owned());
        return Ok(CoachOutcome {
            message: Some(message),
        });
    }
    match adjustments_from(&state.catalog, profile, &latest.plan, &advice.value) {
        Ok(adjustments) if adjustments.is_empty() => {
            state.store_proposal(None)?;
            Ok(CoachOutcome {
                message: Some("The agent found nothing to change.".to_owned()),
            })
        }
        Ok(adjustments) => {
            state.store_proposal(Some(Proposal {
                revision_id: latest.id.0,
                adjustments,
            }))?;
            Ok(CoachOutcome { message: None })
        }
        Err(_) => {
            state.store_proposal(None)?;
            Ok(CoachOutcome {
                message: Some(AdviceFailure::BadReply.notice()),
            })
        }
    }
}

pub(super) async fn apply_proposal(
    state: &AppState,
    revision_id: u64,
) -> Result<AgentApply, AppError> {
    let stored = state.stored_proposal()?;
    let catalog = Arc::clone(&state.catalog);
    let block = state.config.block_minutes;
    let clock = Arc::clone(&state.clock);
    let outcome = state
        .store
        .edit(|memory| {
            let Some(latest) = memory.latest() else {
                return Ok(AgentApply::Stale);
            };
            if latest.id.0 != revision_id {
                return Ok(AgentApply::Stale);
            }
            let Some(proposal) = stored.clone() else {
                return Ok(AgentApply::Stale);
            };
            if proposal.revision_id != latest.id.0 || proposal.adjustments.is_empty() {
                return Ok(AgentApply::Stale);
            }
            let profile = memory
                .profile
                .clone()
                .ok_or(AppError::Form("Save a profile first."))?;
            if check_adjustments(&latest.plan, &profile, &catalog, &proposal.adjustments).is_err() {
                return Ok(AgentApply::Rejected);
            }
            let revision = apply_adjustments(
                latest,
                &profile,
                &proposal.adjustments,
                &catalog,
                block,
                clock.as_ref(),
            )?;
            memory
                .log
                .as_mut()
                .ok_or(AppError::Store)?
                .record(revision)?;
            Ok(AgentApply::Applied)
        })
        .await?;
    if !matches!(outcome, AgentApply::Stale) {
        state.store_proposal(None)?;
    }
    Ok(outcome)
}

fn stale() -> CoachOutcome {
    CoachOutcome {
        message: Some(STALE_NOTICE.to_owned()),
    }
}

/// The system prompt, with the years rule that the checks enforce.
fn system_prompt() -> String {
    SYSTEM.replace("{min_years}", &MIN_SOURCE_YEARS.to_string())
}

fn coach_task(catalog: &Catalog, profile: &Profile, plan: &Plan) -> Task<AgentReply> {
    Task::new(
        system_prompt(),
        user_text(catalog, profile, plan),
        AgentReply {
            adjustments: Vec::new(),
        },
    )
}

fn user_text(catalog: &Catalog, profile: &Profile, plan: &Plan) -> String {
    let mut text = String::from("Profile:\n");
    let extra_skills = profile.skills.len().saturating_sub(LIST_CAP);
    for skill in profile.skills.iter().take(LIST_CAP) {
        let name = catalog
            .skill_name(skill.skill_id)
            .unwrap_or("unknown skill");
        let years = skill
            .years
            .map(|years| format!(", {years} years"))
            .unwrap_or_default();
        let _ = writeln!(
            text,
            "- {} {name}, {}{years}",
            skill.skill_id.get(),
            level_name(skill.level)
        );
    }
    if extra_skills > 0 {
        let _ = writeln!(text, "- and {extra_skills} more");
    }
    text.push_str("\nAdjustable steps:\n");
    let mut shown = 0usize;
    let mut hidden = 0usize;
    for step in &plan.steps {
        let Some(note) = adjustable_note(catalog, profile, step) else {
            continue;
        };
        if shown >= LIST_CAP {
            hidden += 1;
            continue;
        }
        shown += 1;
        let name = catalog.skill_name(step.skill_id).unwrap_or("unknown skill");
        let _ = writeln!(
            text,
            "- {} {name}, {}, {} min. {note}",
            step.skill_id.get(),
            step.action,
            step.minutes
        );
    }
    if shown == 0 {
        text.push_str("- none\n");
    } else if hidden > 0 {
        let _ = writeln!(text, "- and {hidden} more");
    }
    text
}

fn has_adjustable_step(catalog: &Catalog, profile: &Profile, plan: &Plan) -> bool {
    plan.steps
        .iter()
        .any(|step| adjustable_note(catalog, profile, step).is_some())
}

fn adjustable_note(
    catalog: &Catalog,
    profile: &Profile,
    step: &crate::domain::Step,
) -> Option<String> {
    if step.origin == Origin::Llm
        || step.is_done()
        || step.done_blocks > 0
        || step.kept_from_previous_goal
    {
        return None;
    }
    if !matches!(step.action, Action::Learn | Action::Review) {
        return None;
    }
    let meta = catalog.meta(step.skill_id)?;
    let note = transfer_note(catalog, meta, profile, step.skill_id);
    if note.is_empty() {
        None
    } else {
        Some(note)
    }
}

fn transfer_note(
    catalog: &Catalog,
    meta: &SkillMeta,
    profile: &Profile,
    target: SkillId,
) -> String {
    let mut notes = Vec::new();
    for transfer in &meta.transfers_from {
        if transfer.from == target || !can_justify(profile, transfer.from) {
            continue;
        }
        let name = catalog.skill_name(transfer.from).unwrap_or("a known skill");
        let strength = match transfer.strength {
            Strength::Full => "full",
            Strength::Partial => "partial",
        };
        let why = clip(&transfer.why, NOTE_CAP).trim();
        notes.push(format!(
            "transfer from {} {name} ({strength}): {why}",
            transfer.from.get()
        ));
    }
    notes.join("; ")
}

fn adjustments_from(
    catalog: &Catalog,
    profile: &Profile,
    plan: &Plan,
    reply: &AgentReply,
) -> Result<Vec<Adjustment>, Vec<RepairIssue>> {
    let mut adjustments = Vec::new();
    let mut problems = Vec::new();
    for wire in &reply.adjustments {
        let Some(skill_id) = catalog.skill_id(wire.skill_id) else {
            problems.push(AdjustmentProblem::NotInCatalog(wire.skill_id).into());
            continue;
        };
        let Some(because) = catalog.skill_id(wire.because_skill_id) else {
            problems.push(AdjustmentProblem::NotInCatalog(wire.because_skill_id).into());
            continue;
        };
        adjustments.push(Adjustment {
            skill_id,
            action: wire.action,
            because,
            reason: wire.reason.clone(),
        });
    }
    if let Err(more) = check_adjustments(plan, profile, catalog, &adjustments) {
        problems.extend(more.into_iter().map(RepairIssue::from));
    }
    if problems.is_empty() {
        Ok(adjustments)
    } else {
        Err(problems)
    }
}

impl From<AdjustmentProblem> for RepairIssue {
    fn from(problem: AdjustmentProblem) -> Self {
        match problem {
            AdjustmentProblem::NotInCatalog(id) => Self::UnknownSkill(id),
            other => Self::Other(other.to_string()),
        }
    }
}

fn level_name(level: Level) -> &'static str {
    match level {
        Level::None => "none",
        Level::Aware => "aware",
        Level::Working => "working",
        Level::Fluent => "fluent",
    }
}

#[cfg(test)]
mod tests {
    use super::{has_adjustable_step, system_prompt, user_text, AgentReply, WireAdjustment};
    use crate::domain::{
        can_justify, plan_goal, Action, AdjustmentProblem, Availability, Catalog, Level, Origin,
        Plan, Profile, ProfileSkill,
    };
    use crate::llm::RepairIssue;
    use chrono::NaiveDate;
    use std::num::NonZeroU16;

    const DEMO: &[(u32, Level, Option<u16>)] = &[
        (26, Level::Working, Some(8)),
        (33, Level::Working, Some(6)),
        (49, Level::Working, Some(5)),
        (256, Level::Working, Some(8)),
        (452, Level::Working, Some(4)),
    ];

    fn embedded() -> Catalog {
        Catalog::from_embedded().expect("catalog")
    }

    fn learner(catalog: &Catalog, goal: &str, skills: &[(u32, Level, Option<u16>)]) -> Profile {
        Profile {
            skills: skills
                .iter()
                .map(|&(id, level, years)| ProfileSkill {
                    skill_id: catalog.skill_id(id).expect("skill"),
                    level,
                    years,
                    origin: Origin::User,
                })
                .collect(),
            availability: Availability {
                minutes_per_day: 60,
                days_per_week: 5,
                target_date: None,
            },
            goal_id: catalog.goal(goal).expect("goal").id.clone(),
        }
    }

    fn rules_plan(catalog: &Catalog, profile: &Profile) -> Plan {
        let goal = catalog.goal(profile.goal_id.as_str()).expect("goal");
        plan_goal(
            profile,
            goal,
            catalog,
            NonZeroU16::new(20).expect("block"),
            NaiveDate::from_ymd_opt(2026, 12, 7).expect("date"),
        )
        .expect("plan")
    }

    /// The lines under "Adjustable steps:".
    fn adjustable_lines(prompt: &str) -> Vec<&str> {
        prompt
            .split_once("Adjustable steps:\n")
            .expect("adjustable section")
            .1
            .lines()
            .collect()
    }

    fn listed(prompt: &str, id: u32) -> bool {
        let prefix = format!("- {id} ");
        adjustable_lines(prompt)
            .iter()
            .any(|line| line.starts_with(&prefix))
    }

    #[test]
    fn the_prompt_lists_each_skill_with_its_level_and_years() {
        let catalog = embedded();
        let profile = learner(
            &catalog,
            "rust-backend",
            &[(26, Level::Working, Some(8)), (33, Level::Fluent, None)],
        );
        let prompt = user_text(&catalog, &profile, &rules_plan(&catalog, &profile));
        assert!(
            prompt.starts_with(
                "Profile:\n- 26 TypeScript, working, 8 years\n- 33 Node.js, fluent\n\n"
            ),
            "{prompt}"
        );
        assert!(!prompt.contains(" more\n"), "{prompt}");
    }

    #[test]
    fn the_prompt_offers_only_open_steps_with_a_known_curated_transfer() {
        let catalog = embedded();
        let profile = learner(&catalog, "rust-backend", DEMO);
        let plan = rules_plan(&catalog, &profile);
        let prompt = user_text(&catalog, &profile, &plan);
        let mut offered = 0;
        for step in &plan.steps {
            let meta = catalog.meta(step.skill_id).expect("meta");
            let known_transfer = meta.transfers_from.iter().any(|transfer| {
                transfer.from != step.skill_id && can_justify(&profile, transfer.from)
            });
            let open = matches!(step.action, Action::Learn | Action::Review);
            let id = step.skill_id.get();
            assert_eq!(
                listed(&prompt, id),
                known_transfer && open,
                "{id}:\n{prompt}"
            );
            offered += usize::from(known_transfer && open);
        }
        assert!(offered >= 4, "{prompt}");
        assert!(offered < plan.steps.len(), "{prompt}");
        assert!(
            prompt.contains(
                "transfer from 26 TypeScript (partial): Interfaces and generics map onto traits only in part"
            ),
            "{prompt}"
        );
        assert!(!prompt.contains(" more\n"), "{prompt}");
    }

    #[test]
    fn steps_the_coach_may_not_change_are_left_out_of_the_prompt() {
        let catalog = embedded();
        let profile = learner(&catalog, "rust-backend", DEMO);
        let plan = rules_plan(&catalog, &profile);
        let before = user_text(&catalog, &profile, &plan);
        let offered: Vec<u32> = plan
            .steps
            .iter()
            .map(|step| step.skill_id.get())
            .filter(|id| listed(&before, *id))
            .collect();
        assert!(offered.len() >= 5, "{before}");

        let mut changed = plan.clone();
        for step in &mut changed.steps {
            let id = step.skill_id.get();
            if id == offered[0] {
                step.origin = Origin::Llm;
            } else if id == offered[1] {
                step.done_blocks = 1;
            } else if id == offered[2] {
                step.kept_from_previous_goal = true;
            } else if id == offered[3] {
                step.action = Action::Skip;
            }
        }
        let after = user_text(&catalog, &profile, &changed);
        for id in &offered[..4] {
            assert!(!listed(&after, *id), "{id}:\n{after}");
        }
        for id in &offered[4..] {
            assert!(listed(&after, *id), "{id}:\n{after}");
        }
    }

    #[test]
    fn a_learner_with_one_year_in_each_source_is_offered_no_step() {
        let catalog = embedded();
        let junior: Vec<(u32, Level, Option<u16>)> = DEMO
            .iter()
            .map(|&(id, level, _)| (id, level, Some(1)))
            .collect();
        let profile = learner(&catalog, "rust-backend", &junior);
        let plan = rules_plan(&catalog, &profile);
        let prompt = user_text(&catalog, &profile, &plan);
        assert!(
            prompt.contains("- 26 TypeScript, working, 1 years\n"),
            "{prompt}"
        );
        assert!(
            prompt.ends_with("\nAdjustable steps:\n- none\n"),
            "{prompt}"
        );
        assert!(!has_adjustable_step(&catalog, &profile, &plan));

        let demo = learner(&catalog, "rust-backend", DEMO);
        assert!(has_adjustable_step(
            &catalog,
            &demo,
            &rules_plan(&catalog, &demo)
        ));
    }

    #[test]
    fn the_system_prompt_states_the_years_rule_the_checks_enforce() {
        let system = system_prompt();
        assert!(
            system.contains(
                "When the profile gives years for that source skill, it needs at least 2 years."
            ),
            "{system}"
        );
        assert!(!system.contains("{min_years}"), "{system}");
    }

    #[test]
    fn a_profile_with_no_curated_transfer_offers_no_step() {
        let catalog = embedded();
        let profile = learner(
            &catalog,
            "rust-backend",
            &[(75, Level::Working, Some(6)), (92, Level::Working, Some(5))],
        );
        let prompt = user_text(&catalog, &profile, &rules_plan(&catalog, &profile));
        assert!(
            prompt.ends_with("\nAdjustable steps:\n- none\n"),
            "{prompt}"
        );
    }

    /// Skill 1 is known. Skill 2 is known below the goal and lists itself,
    /// skill 1, and the unknown skill 4 as sources. Skills 101 to 114 each
    /// transfer from skill 1. Skills 201 to 213 only pad the profile.
    fn wide_catalog() -> Catalog {
        let mut skills = vec![
            r#"{"id":1,"name":"One","parent_id":null}"#.to_owned(),
            r#"{"id":2,"name":"Two","parent_id":null}"#.to_owned(),
            r#"{"id":4,"name":"Four","parent_id":null}"#.to_owned(),
        ];
        let mut meta = vec![r#"{"id":2,"minutes":60,"requires":[],"transfers_from":[
                {"from":2,"strength":"full","why":"itself"},
                {"from":1,"strength":"partial","why":"one carries over"},
                {"from":4,"strength":"partial","why":"four carries over"}]}"#
            .to_owned()];
        let mut required = vec![r#"{"skill_id":2,"level":"fluent"}"#.to_owned()];
        for id in 101..=114 {
            skills.push(format!(
                r#"{{"id":{id},"name":"Target {id}","parent_id":null}}"#
            ));
            meta.push(format!(
                r#"{{"id":{id},"minutes":60,"requires":[],"transfers_from":[{{"from":1,"strength":"partial","why":"one carries over"}}]}}"#
            ));
            required.push(format!(r#"{{"skill_id":{id},"level":"working"}}"#));
        }
        for id in 201..=213 {
            skills.push(format!(
                r#"{{"id":{id},"name":"Pad {id}","parent_id":null}}"#
            ));
        }
        Catalog::from_strs(
            &format!("[{}]", skills.join(",")),
            &format!("[{}]", meta.join(",")),
            &format!(
                r#"[{{"id":"g","name":"G","required":[{}]}}]"#,
                required.join(",")
            ),
        )
        .expect("catalog")
    }

    #[test]
    fn a_transfer_note_names_only_known_sources_other_than_the_step() {
        let catalog = wide_catalog();
        let profile = learner(
            &catalog,
            "g",
            &[(1, Level::Working, None), (2, Level::Working, None)],
        );
        let prompt = user_text(&catalog, &profile, &rules_plan(&catalog, &profile));
        let line = adjustable_lines(&prompt)
            .into_iter()
            .find(|line| line.starts_with("- 2 "))
            .expect("step 2 is offered");
        assert!(
            line.ends_with("transfer from 1 One (partial): one carries over"),
            "{line}"
        );
    }

    #[test]
    fn a_source_with_too_few_years_is_left_out_of_the_note() {
        let catalog = wide_catalog();
        let profile = learner(
            &catalog,
            "g",
            &[(1, Level::Working, Some(1)), (4, Level::Working, Some(5))],
        );
        let prompt = user_text(&catalog, &profile, &rules_plan(&catalog, &profile));
        let lines = adjustable_lines(&prompt);
        assert_eq!(lines.len(), 1, "{prompt}");
        assert!(lines[0].starts_with("- 2 Two, "), "{prompt}");
        assert!(
            lines[0].ends_with("transfer from 4 Four (partial): four carries over"),
            "{prompt}"
        );
    }

    #[test]
    fn long_lists_are_cut_at_twelve_with_a_count() {
        let catalog = wide_catalog();
        let mut skills = vec![(1, Level::Working, None)];
        skills.extend((201..=213).map(|id| (id, Level::Working, None)));
        let profile = learner(&catalog, "g", &skills);
        let prompt = user_text(&catalog, &profile, &rules_plan(&catalog, &profile));
        let (profile_part, steps_part) = prompt
            .split_once("\nAdjustable steps:\n")
            .expect("sections");
        let profile_lines: Vec<&str> = profile_part.lines().skip(1).collect();
        assert_eq!(profile_lines.len(), 13, "{prompt}");
        assert_eq!(profile_lines[12], "- and 2 more", "{prompt}");
        // Steps 2 and 101 to 114 all transfer from skill 1: 15 offered.
        let step_lines: Vec<&str> = steps_part.lines().collect();
        assert_eq!(step_lines.len(), 13, "{prompt}");
        assert_eq!(step_lines[12], "- and 3 more", "{prompt}");
    }

    #[test]
    fn an_unknown_skill_reads_like_not_in_catalog() {
        let id = 999_999;
        assert_eq!(
            RepairIssue::UnknownSkill(id).to_string(),
            AdjustmentProblem::NotInCatalog(id).to_string()
        );
        assert_eq!(
            RepairIssue::from(AdjustmentProblem::NotInCatalog(id)),
            RepairIssue::UnknownSkill(id)
        );
    }

    #[test]
    fn the_wire_format_rejects_unknown_fields() {
        assert!(serde_json::from_str::<AgentReply>(r#"{"adjustments":[]}"#).is_ok());
        assert!(serde_json::from_str::<AgentReply>(r#"{"adjustments":[],"extra":1}"#).is_err());
        assert!(serde_json::from_str::<AgentReply>("{}").is_err());
        let extra = r#"{"skill_id":1,"action":"review","because_skill_id":2,"reason":"because","extra":true}"#;
        assert!(serde_json::from_str::<WireAdjustment>(extra).is_err());
        let ok = r#"{"skill_id":1,"action":"review","because_skill_id":2,"reason":"because"}"#;
        assert!(serde_json::from_str::<WireAdjustment>(ok).is_ok());
    }
}
