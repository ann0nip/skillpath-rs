//! Path coach. The rules path is already on the page. The model may only
//! cheapen a step that has a curated transfer, and nothing changes until Apply.

use super::banner::STALE_NOTICE;
use super::error::AppError;
use super::store::Memory;
use super::AppState;
use crate::domain::{
    apply_adjustments, check_adjustments, Action, Adjustment, AdjustmentProblem, Catalog, Level,
    Origin, Plan, PlanRevision, Profile, SkillId, SkillMeta, Strength,
};
use crate::llm::{
    run_task_within, AdviceFailure, AdviceOrigin, ProposalValidator, RepairIssue, Task, TaskLimits,
};
use serde::Deserialize;
use std::sync::Arc;

const LIST_CAP: usize = 12;
const NOTE_CAP: usize = 120;

const SYSTEM: &str = r#"You are a path coach. Reply with one JSON object only, no markdown.
{"adjustments":[{"skill_id":1,"action":"review","because_skill_id":2,"reason":"why"}]}
action is the new action: "review" or "skip".
Make a step exactly one level cheaper: learn becomes review, or review becomes skip. Never learn to skip. Do not add steps. Do not reorder.
Only change a step that has a curated transfer from a skill the learner already knows. Cite that source skill as because_skill_id.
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
            let Some(latest) = tip(memory) else {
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
                &latest,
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

fn tip(memory: &Memory) -> Option<PlanRevision> {
    memory.log.as_ref()?.latest().cloned()
}

fn coach_task(catalog: &Catalog, profile: &Profile, plan: &Plan) -> Task<AgentReply> {
    Task::new(
        SYSTEM,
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
        text.push_str(&format!(
            "- {} {name}, {}{years}\n",
            skill.skill_id.get(),
            level_name(skill.level)
        ));
    }
    if extra_skills > 0 {
        text.push_str(&format!("- and {extra_skills} more\n"));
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
        text.push_str(&format!(
            "- {} {name}, {}, {} min. {note}\n",
            step.skill_id.get(),
            step.action,
            step.minutes
        ));
    }
    if shown == 0 {
        text.push_str("- none\n");
    } else if hidden > 0 {
        text.push_str(&format!("- and {hidden} more\n"));
    }
    text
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
        if transfer.from == target || !profile.level(transfer.from).is_known() {
            continue;
        }
        let name = catalog.skill_name(transfer.from).unwrap_or("a known skill");
        let strength = match transfer.strength {
            Strength::Full => "full",
            Strength::Partial => "partial",
        };
        let why = clip(&transfer.why, NOTE_CAP);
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

fn clip(text: &str, max_chars: usize) -> &str {
    let end = text
        .char_indices()
        .nth(max_chars)
        .map(|(index, _)| index)
        .unwrap_or(text.len());
    text[..end].trim()
}

#[cfg(test)]
mod tests {
    use super::{AgentReply, WireAdjustment};
    use crate::domain::AdjustmentProblem;
    use crate::llm::RepairIssue;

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
