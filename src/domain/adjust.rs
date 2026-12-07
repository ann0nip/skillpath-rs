//! Coach proposals. Pure checks, then one new revision. No IO.

use super::catalog::Catalog;
use super::error::PlanError;
use super::plan::{blocks, capped_block, duration_minutes, finalize, Plan, Reason};
use super::revision::{child, schedule_from, Clock, PlanRevision};
use super::types::{Action, Origin, Profile, SkillId, SkillMeta};
use std::collections::BTreeSet;
use std::num::NonZeroU16;
use thiserror::Error;

const MAX_ADJUSTMENTS: usize = 8;
const MAX_REASON_CHARS: usize = 200;

/// One cheaper step the coach wants applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Adjustment {
    pub skill_id: SkillId,
    pub action: Action,
    /// A curated transfer source the learner already knows.
    pub because: SkillId,
    pub reason: String,
}

/// Why a proposal cannot be applied. The text is what a repair prompt shows.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum AdjustmentProblem {
    #[error("skill {0} is not in the catalog")]
    NotInCatalog(u32),

    #[error("skill {0} is not a step in this plan")]
    NotInPlan(SkillId),

    #[error("skill {0} is already done")]
    Done(SkillId),

    #[error("skill {0} is already started")]
    Started(SkillId),

    #[error("skill {0} is kept from a previous goal")]
    Kept(SkillId),

    #[error("skill {0} was already changed by the agent")]
    AlreadyAdvised(SkillId),

    #[error("skill {skill} cannot change from {from} to {to}; only one level cheaper is allowed")]
    NotOneLevel {
        skill: SkillId,
        from: Action,
        to: Action,
    },

    #[error("skill {0} has no curated transfer from a skill you already know")]
    NoKnownTransfer(SkillId),
    #[error(
        "skill {0} has curated transfers only from skills with fewer than {MIN_SOURCE_YEARS} years"
    )]
    SourcesTooNew(SkillId),

    #[error("skill {0} cannot cite itself")]
    BecauseIsTarget(SkillId),

    #[error("skill {because} is not a curated transfer source for skill {skill}")]
    BecauseNotSource { skill: SkillId, because: SkillId },

    #[error("skill {0} is not a skill you already know")]
    BecauseNotKnown(SkillId),

    #[error(
        "skill {because} has too few years ({years}); a cited skill needs at least {MIN_SOURCE_YEARS}"
    )]
    TooFewYears { because: SkillId, years: u16 },

    #[error("the reason for skill {0} is empty")]
    EmptyReason(SkillId),

    #[error("the reason for skill {0} is longer than 200 characters")]
    ReasonTooLong(SkillId),

    #[error("skill {0} is listed more than once")]
    Duplicate(SkillId),

    #[error("at most 8 adjustments are allowed")]
    TooMany,
}

/// An empty list is valid: the coach found nothing to change.
pub fn check_adjustments(
    plan: &Plan,
    profile: &Profile,
    catalog: &Catalog,
    adjustments: &[Adjustment],
) -> Result<(), Vec<AdjustmentProblem>> {
    if adjustments.is_empty() {
        return Ok(());
    }
    let mut problems = Vec::new();
    if adjustments.len() > MAX_ADJUSTMENTS {
        problems.push(AdjustmentProblem::TooMany);
    }
    let mut seen = BTreeSet::new();
    for adjustment in adjustments {
        if !seen.insert(adjustment.skill_id) {
            problems.push(AdjustmentProblem::Duplicate(adjustment.skill_id));
        }
        problems.extend(check_one(plan, profile, catalog, adjustment));
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

fn check_one(
    plan: &Plan,
    profile: &Profile,
    catalog: &Catalog,
    adjustment: &Adjustment,
) -> Vec<AdjustmentProblem> {
    let mut problems = Vec::new();
    if !catalog.contains(adjustment.skill_id) {
        problems.push(AdjustmentProblem::NotInCatalog(adjustment.skill_id.get()));
        return problems;
    }
    let Some(step) = plan
        .steps
        .iter()
        .find(|step| step.skill_id == adjustment.skill_id)
    else {
        problems.push(AdjustmentProblem::NotInPlan(adjustment.skill_id));
        return problems;
    };
    if step.origin == Origin::Llm {
        problems.push(AdjustmentProblem::AlreadyAdvised(step.skill_id));
        return problems;
    }
    if step.is_done() {
        problems.push(AdjustmentProblem::Done(step.skill_id));
    } else if step.done_blocks > 0 {
        problems.push(AdjustmentProblem::Started(step.skill_id));
    }
    if step.kept_from_previous_goal {
        problems.push(AdjustmentProblem::Kept(step.skill_id));
    }
    if !one_level_cheaper(step.action, adjustment.action) {
        problems.push(AdjustmentProblem::NotOneLevel {
            skill: step.skill_id,
            from: step.action,
            to: adjustment.action,
        });
    }
    if adjustment.because == step.skill_id {
        problems.push(AdjustmentProblem::BecauseIsTarget(step.skill_id));
    } else if !catalog.contains(adjustment.because) {
        problems.push(AdjustmentProblem::NotInCatalog(adjustment.because.get()));
    } else if let Some(meta) = catalog.meta(step.skill_id) {
        classify_because(
            &mut problems,
            meta,
            profile,
            step.skill_id,
            adjustment.because,
        );
    } else {
        problems.push(AdjustmentProblem::NoKnownTransfer(step.skill_id));
    }
    let reason = adjustment.reason.trim();
    if reason.is_empty() {
        problems.push(AdjustmentProblem::EmptyReason(step.skill_id));
    } else if reason.chars().count() > MAX_REASON_CHARS {
        problems.push(AdjustmentProblem::ReasonTooLong(step.skill_id));
    }
    problems
}

fn classify_because(
    problems: &mut Vec<AdjustmentProblem>,
    meta: &SkillMeta,
    profile: &Profile,
    skill: SkillId,
    because: SkillId,
) {
    let listed = meta
        .transfers_from
        .iter()
        .any(|transfer| transfer.from == because);
    if listed && profile.level(because).is_known() {
        if let Some(years) = profile
            .years(because)
            .filter(|years| *years < MIN_SOURCE_YEARS)
        {
            problems.push(AdjustmentProblem::TooFewYears { because, years });
            return;
        }
    }
    let sources = known_sources(meta, profile, skill);
    if sources.is_empty() {
        let too_new = meta
            .transfers_from
            .iter()
            .any(|transfer| transfer.from != skill && profile.level(transfer.from).is_known());
        problems.push(if too_new {
            AdjustmentProblem::SourcesTooNew(skill)
        } else {
            AdjustmentProblem::NoKnownTransfer(skill)
        });
        return;
    }
    if sources.contains(&because) {
        return;
    }
    if listed && !profile.level(because).is_known() {
        problems.push(AdjustmentProblem::BecauseNotKnown(because));
    } else {
        problems.push(AdjustmentProblem::BecauseNotSource { skill, because });
    }
}

/// The fewest years with a skill that let it justify a cheaper step. A skill
/// listed without years is judged by its level alone.
pub const MIN_SOURCE_YEARS: u16 = 2;

/// Whether the coach may cite `source`: the learner knows it (working or
/// better) and, when years are set, has at least [`MIN_SOURCE_YEARS`] of them.
pub fn can_justify(profile: &Profile, source: SkillId) -> bool {
    profile.level(source).is_known()
        && profile
            .years(source)
            .is_none_or(|years| years >= MIN_SOURCE_YEARS)
}

/// Curated transfer sources the learner already knows, excluding the step itself.
fn known_sources(meta: &SkillMeta, profile: &Profile, target: SkillId) -> Vec<SkillId> {
    let mut sources = Vec::new();
    for transfer in &meta.transfers_from {
        if transfer.from == target {
            continue;
        }
        if can_justify(profile, transfer.from) && !sources.contains(&transfer.from) {
            sources.push(transfer.from);
        }
    }
    sources
}

fn one_level_cheaper(from: Action, to: Action) -> bool {
    matches!(
        (from, to),
        (Action::Learn, Action::Review) | (Action::Review, Action::Skip)
    )
}

/// Copies `latest`, cheapens the listed steps, and schedules from today.
///
/// The caller records the revision. Every step field other than the action,
/// the advisor reason, the minutes, the blocks, and the origin is kept.
pub fn apply_adjustments(
    latest: &PlanRevision,
    profile: &Profile,
    adjustments: &[Adjustment],
    catalog: &Catalog,
    block_minutes: NonZeroU16,
    clock: &dyn Clock,
) -> Result<PlanRevision, PlanError> {
    if check_adjustments(&latest.plan, profile, catalog, adjustments).is_err() {
        return Err(PlanError::AdjustmentRejected);
    }
    let block_minutes = capped_block(block_minutes, &profile.availability)?;
    let mut steps = latest.plan.steps.clone();
    for adjustment in adjustments {
        let Some(step) = steps
            .iter_mut()
            .find(|step| step.skill_id == adjustment.skill_id)
        else {
            return Err(PlanError::StepNotInPlan(adjustment.skill_id));
        };
        let Some(meta) = catalog.meta(step.skill_id) else {
            return Err(PlanError::UnknownSkill(step.skill_id));
        };
        let partial = meta.transfers_from.iter().any(|transfer| {
            transfer.strength == super::types::Strength::Partial
                && profile.level(transfer.from).is_known()
        });
        let minutes = duration_minutes(adjustment.action, meta.minutes, partial);
        step.action = adjustment.action;
        step.reason = Reason::Advisor {
            text: adjustment.reason.trim().to_owned(),
        };
        step.minutes = minutes;
        step.blocks = blocks(minutes, block_minutes);
        step.origin = Origin::Llm;
    }
    let anchor = schedule_from(latest.plan.anchor, clock);
    let plan = finalize(steps, anchor, &profile.availability)?;
    Ok(child(
        latest,
        super::types::RevisionSource::Agent,
        latest.goal_id.clone(),
        plan,
        clock,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::plan::blocks;
    use crate::domain::types::{
        Availability, GoalId, Level, Origin, ProfileSkill, RevisionId, RevisionSource,
    };
    use crate::domain::FixedClock;
    use chrono::{NaiveDate, TimeZone, Utc};

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).expect("date")
    }

    fn catalog() -> Catalog {
        Catalog::from_strs(
            r#"[
                {"id":1,"name":"TypeScript","parent_id":null},
                {"id":2,"name":"Traits","parent_id":null},
                {"id":3,"name":"Rust","parent_id":null},
                {"id":4,"name":"Node.js","parent_id":null}
            ]"#,
            r#"[
                {"id":2,"minutes":60,"requires":[],"transfers_from":[
                    {"from":1,"strength":"partial","why":"interfaces carry over in part"},
                    {"from":4,"strength":"partial","why":"not known in the profile"}
                ]},
                {"id":3,"minutes":30,"requires":[],"transfers_from":[]}
            ]"#,
            r#"[{"id":"g","name":"G","required":[{"skill_id":2,"level":"working"},{"skill_id":3,"level":"working"}]}]"#,
        )
        .expect("catalog")
    }

    fn profile(known: &[(u32, Level)]) -> Profile {
        Profile {
            skills: known
                .iter()
                .map(|(id, level)| ProfileSkill {
                    skill_id: SkillId(*id),
                    level: *level,
                    years: None,
                    origin: Origin::User,
                })
                .collect(),
            availability: Availability {
                minutes_per_day: 60,
                days_per_week: 5,
                target_date: None,
            },
            goal_id: GoalId::new("g"),
        }
    }

    fn learner() -> Profile {
        profile(&[(1, Level::Working)])
    }

    fn step(id: u32, action: Action, minutes: u16) -> crate::domain::Step {
        crate::domain::Step {
            skill_id: SkillId(id),
            action,
            reason: Reason::Scratch,
            minutes,
            blocks: blocks(minutes, NonZeroU16::new(20).expect("block")),
            done_blocks: 0,
            origin: Origin::Rules,
            kept_from_previous_goal: false,
        }
    }

    fn sample_plan() -> Plan {
        let anchor = date(2026, 12, 1);
        Plan {
            steps: vec![step(2, Action::Learn, 45), step(3, Action::Learn, 30)],
            total_minutes: 75,
            remaining_minutes: 75,
            anchor,
            eta: anchor,
        }
    }

    fn revision(plan: Plan) -> PlanRevision {
        PlanRevision {
            id: RevisionId(1),
            parent: None,
            source: RevisionSource::Initial,
            goal_id: GoalId::new("g"),
            created_at: Utc.with_ymd_and_hms(2026, 12, 1, 0, 0, 0).unwrap(),
            plan,
        }
    }

    fn change(skill: u32, action: Action, because: u32, reason: &str) -> Adjustment {
        Adjustment {
            skill_id: SkillId(skill),
            action,
            because: SkillId(because),
            reason: reason.to_owned(),
        }
    }

    fn problems(adjustments: &[Adjustment]) -> Vec<AdjustmentProblem> {
        check_adjustments(&sample_plan(), &learner(), &catalog(), adjustments)
            .expect_err("the adjustment should be rejected")
    }

    fn assert_problem(adjustments: &[Adjustment], expected: &AdjustmentProblem) {
        let found = problems(adjustments);
        assert!(
            found.contains(expected),
            "missing {expected:?} in {found:?}"
        );
    }

    #[test]
    fn an_empty_list_is_valid() {
        assert!(check_adjustments(&sample_plan(), &learner(), &catalog(), &[]).is_ok());
    }

    #[test]
    fn one_level_down_is_valid() {
        let catalog = catalog();
        let profile = learner();
        let mut plan = sample_plan();
        assert!(check_adjustments(
            &plan,
            &profile,
            &catalog,
            &[change(
                2,
                Action::Review,
                1,
                "TypeScript covers part of this."
            )]
        )
        .is_ok());
        plan.steps[0].action = Action::Review;
        assert!(check_adjustments(
            &plan,
            &profile,
            &catalog,
            &[change(2, Action::Skip, 1, "A short review is enough.")]
        )
        .is_ok());
    }

    #[test]
    fn an_unknown_skill_is_rejected() {
        assert_problem(
            &[change(999999, Action::Review, 1, "missing")],
            &AdjustmentProblem::NotInCatalog(999999),
        );
        let text = AdjustmentProblem::NotInCatalog(999999).to_string();
        assert_eq!(text, "skill 999999 is not in the catalog");
    }

    #[test]
    fn a_skill_outside_the_plan_is_rejected() {
        assert_problem(
            &[change(1, Action::Review, 1, "not a step")],
            &AdjustmentProblem::NotInPlan(SkillId(1)),
        );
    }

    #[test]
    fn a_done_step_is_rejected() {
        let mut plan = sample_plan();
        let parts = u16::try_from(plan.steps[0].blocks.len()).expect("parts");
        plan.steps[0].done_blocks = parts;
        let found = check_adjustments(
            &plan,
            &learner(),
            &catalog(),
            &[change(2, Action::Review, 1, "already finished")],
        )
        .expect_err("done");
        assert!(found.contains(&AdjustmentProblem::Done(SkillId(2))));
        assert!(!found.contains(&AdjustmentProblem::Started(SkillId(2))));
    }

    #[test]
    fn a_started_step_is_rejected() {
        let mut plan = sample_plan();
        plan.steps[0].done_blocks = 1;
        let found = check_adjustments(
            &plan,
            &learner(),
            &catalog(),
            &[change(2, Action::Review, 1, "already started")],
        )
        .expect_err("started");
        assert!(found.contains(&AdjustmentProblem::Started(SkillId(2))));
    }

    #[test]
    fn a_step_the_agent_already_changed_cannot_be_cheapened_again() {
        let mut plan = sample_plan();
        plan.steps[0].action = Action::Review;
        plan.steps[0].origin = Origin::Llm;
        let found = check_adjustments(
            &plan,
            &learner(),
            &catalog(),
            &[change(2, Action::Skip, 1, "a second pass")],
        )
        .expect_err("already advised");
        assert!(found.contains(&AdjustmentProblem::AlreadyAdvised(SkillId(2))));
    }

    #[test]
    fn a_kept_step_is_rejected() {
        let mut plan = sample_plan();
        plan.steps[0].kept_from_previous_goal = true;
        let found = check_adjustments(
            &plan,
            &learner(),
            &catalog(),
            &[change(2, Action::Review, 1, "kept")],
        )
        .expect_err("kept");
        assert!(found.contains(&AdjustmentProblem::Kept(SkillId(2))));
    }

    #[test]
    fn learn_to_skip_is_rejected() {
        assert_problem(
            &[change(2, Action::Skip, 1, "too far")],
            &AdjustmentProblem::NotOneLevel {
                skill: SkillId(2),
                from: Action::Learn,
                to: Action::Skip,
            },
        );
    }

    #[test]
    fn a_step_with_no_known_transfer_is_rejected() {
        assert_problem(
            &[change(3, Action::Review, 1, "no transfer")],
            &AdjustmentProblem::NoKnownTransfer(SkillId(3)),
        );
    }

    #[test]
    fn an_unknown_because_is_rejected() {
        assert_problem(
            &[change(2, Action::Review, 999999, "invented source")],
            &AdjustmentProblem::NotInCatalog(999999),
        );
    }

    #[test]
    fn a_because_that_is_not_a_transfer_source_is_rejected() {
        let mut known = learner();
        known.skills.push(ProfileSkill {
            skill_id: SkillId(3),
            level: Level::Working,
            years: None,
            origin: Origin::User,
        });
        let found = check_adjustments(
            &sample_plan(),
            &known,
            &catalog(),
            &[change(2, Action::Review, 3, "Rust is not a source")],
        )
        .expect_err("source");
        assert!(found.contains(&AdjustmentProblem::BecauseNotSource {
            skill: SkillId(2),
            because: SkillId(3),
        }));
    }

    #[test]
    fn a_because_the_learner_does_not_know_is_rejected() {
        let found = check_adjustments(
            &sample_plan(),
            &profile(&[(1, Level::Working), (4, Level::Aware)]),
            &catalog(),
            &[change(2, Action::Review, 4, "only aware")],
        )
        .expect_err("not known");
        assert!(found.contains(&AdjustmentProblem::BecauseNotKnown(SkillId(4))));
    }

    /// The repair names the real problem: Rust is not a source of Traits, so
    /// whether the learner knows Rust does not matter.
    #[test]
    fn a_because_that_is_neither_a_source_nor_known_is_named_as_not_a_source() {
        let found = check_adjustments(
            &sample_plan(),
            &learner(),
            &catalog(),
            &[change(2, Action::Review, 3, "Rust is not a source")],
        )
        .expect_err("not a source");
        assert_eq!(
            found,
            vec![AdjustmentProblem::BecauseNotSource {
                skill: SkillId(2),
                because: SkillId(3),
            }]
        );
    }

    fn with_years(mut profile: Profile, id: u32, years: u16) -> Profile {
        for skill in &mut profile.skills {
            if skill.skill_id == SkillId(id) {
                skill.years = Some(years);
            }
        }
        profile
    }

    #[test]
    fn a_source_with_one_year_cannot_justify_a_change() {
        let found = check_adjustments(
            &sample_plan(),
            &with_years(learner(), 1, 1),
            &catalog(),
            &[change(2, Action::Review, 1, "one year of TypeScript")],
        )
        .expect_err("too few years");
        assert_eq!(
            found,
            vec![AdjustmentProblem::TooFewYears {
                because: SkillId(1),
                years: 1,
            }]
        );
        assert_eq!(
            found[0].to_string(),
            "skill 1 has too few years (1); a cited skill needs at least 2"
        );
    }

    #[test]
    fn a_source_with_two_years_or_no_years_can_justify_a_change() {
        for profile in [with_years(learner(), 1, 2), learner()] {
            let found = check_adjustments(
                &sample_plan(),
                &profile,
                &catalog(),
                &[change(2, Action::Review, 1, "enough TypeScript")],
            );
            assert_eq!(found, Ok(()), "{profile:?}");
        }
    }

    /// Rust is known but is not a source of Traits, so its years do not
    /// matter: the repair says it is not a source.
    #[test]
    fn a_new_skill_that_is_not_a_source_is_named_as_not_a_source() {
        let mut known = learner();
        known.skills.push(ProfileSkill {
            skill_id: SkillId(3),
            level: Level::Working,
            years: Some(1),
            origin: Origin::User,
        });
        let found = check_adjustments(
            &sample_plan(),
            &known,
            &catalog(),
            &[change(2, Action::Review, 3, "Rust is not a source")],
        )
        .expect_err("not a source");
        assert_eq!(
            found,
            vec![AdjustmentProblem::BecauseNotSource {
                skill: SkillId(2),
                because: SkillId(3),
            }]
        );
    }

    /// Skill 1 is the only known source of Traits, and it is too new, so
    /// Traits has no source the coach may cite. The repair says why.
    #[test]
    fn a_step_whose_known_sources_are_too_new_says_they_are_too_new() {
        let found = check_adjustments(
            &sample_plan(),
            &with_years(learner(), 1, 1),
            &catalog(),
            &[change(2, Action::Review, 3, "Rust is not a source")],
        )
        .expect_err("no source");
        assert_eq!(found, vec![AdjustmentProblem::SourcesTooNew(SkillId(2))]);
        assert_eq!(
            found[0].to_string(),
            "skill 2 has curated transfers only from skills with fewer than 2 years"
        );
    }

    /// The learner knows neither source of Traits, so the repair says there
    /// is no known transfer, not that the sources are too new.
    #[test]
    fn a_step_with_no_known_source_says_there_is_no_known_transfer() {
        let found = check_adjustments(
            &sample_plan(),
            &profile(&[(3, Level::Working)]),
            &catalog(),
            &[change(2, Action::Review, 3, "Rust is not a source")],
        )
        .expect_err("no known source");
        assert_eq!(found, vec![AdjustmentProblem::NoKnownTransfer(SkillId(2))]);
    }

    #[test]
    fn a_step_cannot_cite_itself() {
        let catalog = Catalog::from_strs(
            r#"[{"id":2,"name":"Traits","parent_id":null}]"#,
            r#"[{"id":2,"minutes":60,"requires":[],"transfers_from":[{"from":2,"strength":"full","why":"itself"}]}]"#,
            r#"[{"id":"g","name":"G","required":[{"skill_id":2,"level":"working"}]}]"#,
        )
        .expect("catalog");
        let found = check_adjustments(
            &sample_plan(),
            &profile(&[(2, Level::Working)]),
            &catalog,
            &[change(2, Action::Review, 2, "itself")],
        )
        .expect_err("self");
        assert!(found.contains(&AdjustmentProblem::BecauseIsTarget(SkillId(2))));
    }

    #[test]
    fn an_empty_reason_is_rejected() {
        assert_problem(
            &[change(2, Action::Review, 1, "   ")],
            &AdjustmentProblem::EmptyReason(SkillId(2)),
        );
    }

    #[test]
    fn a_reason_over_200_characters_is_rejected() {
        let reason = "a".repeat(201);
        assert_problem(
            &[change(2, Action::Review, 1, &reason)],
            &AdjustmentProblem::ReasonTooLong(SkillId(2)),
        );
        let ok = "b".repeat(200);
        assert!(check_adjustments(
            &sample_plan(),
            &learner(),
            &catalog(),
            &[change(2, Action::Review, 1, &ok)]
        )
        .is_ok());
    }

    #[test]
    fn a_skill_listed_twice_is_rejected() {
        assert_problem(
            &[
                change(2, Action::Review, 1, "once"),
                change(2, Action::Review, 1, "twice"),
            ],
            &AdjustmentProblem::Duplicate(SkillId(2)),
        );
    }

    #[test]
    fn more_than_eight_adjustments_are_rejected() {
        let mut skills = vec![r#"{"id":1,"name":"Known","parent_id":null}"#.to_owned()];
        let mut metas = Vec::new();
        let mut required = Vec::new();
        let mut steps = Vec::new();
        let mut adjustments = Vec::new();
        for id in 2..=10 {
            skills.push(format!(
                r#"{{"id":{id},"name":"Skill {id}","parent_id":null}}"#
            ));
            metas.push(format!(
                r#"{{"id":{id},"minutes":40,"requires":[],"transfers_from":[{{"from":1,"strength":"partial","why":"known"}}]}}"#
            ));
            required.push(format!(r#"{{"skill_id":{id},"level":"working"}}"#));
            steps.push(step(id, Action::Learn, 30));
            adjustments.push(change(id, Action::Review, 1, "cheaper"));
        }
        let catalog = Catalog::from_strs(
            &format!("[{}]", skills.join(",")),
            &format!("[{}]", metas.join(",")),
            &format!(
                r#"[{{"id":"g","name":"G","required":[{}]}}]"#,
                required.join(",")
            ),
        )
        .expect("catalog");
        let anchor = date(2026, 12, 7);
        let plan = Plan {
            steps,
            total_minutes: 0,
            remaining_minutes: 0,
            anchor,
            eta: anchor,
        };
        let found = check_adjustments(&plan, &learner(), &catalog, &adjustments)
            .expect_err("nine adjustments");
        assert!(found.contains(&AdjustmentProblem::TooMany));
        assert!(check_adjustments(&plan, &learner(), &catalog, &adjustments[..8]).is_ok());
    }

    #[test]
    fn apply_cheapens_one_step_and_keeps_the_rest() {
        let catalog = catalog();
        let profile = learner();
        let latest = revision(sample_plan());
        let clock = FixedClock::on(date(2026, 12, 7));
        let next = apply_adjustments(
            &latest,
            &profile,
            &[change(
                2,
                Action::Review,
                1,
                "  TypeScript interfaces cover part of this.  ",
            )],
            &catalog,
            NonZeroU16::new(20).expect("block"),
            &clock,
        )
        .expect("apply");
        assert_eq!(next.source, RevisionSource::Agent);
        assert_eq!(next.parent, Some(latest.id));
        assert_eq!(next.id, RevisionId(2));
        assert_eq!(next.goal_id, latest.goal_id);
        assert_eq!(next.created_at, clock.now());
        assert_eq!(next.plan.anchor, clock.today());
        let changed = &next.plan.steps[0];
        assert_eq!(changed.action, Action::Review);
        assert_eq!(changed.minutes, 25);
        assert_eq!(changed.origin, Origin::Llm);
        assert_eq!(changed.done_blocks, 0);
        assert!(!changed.kept_from_previous_goal);
        assert_eq!(
            changed.reason,
            Reason::Advisor {
                text: "TypeScript interfaces cover part of this.".to_owned()
            }
        );
        assert_eq!(changed.blocks.len(), 2);
        let kept = &next.plan.steps[1];
        assert_eq!(kept.action, Action::Learn);
        assert_eq!(kept.minutes, 30);
        assert_eq!(kept.origin, Origin::Rules);
        assert_eq!(kept.reason, Reason::Scratch);
        assert!(
            next.plan.total_minutes < latest.plan.steps.iter().map(|s| u32::from(s.minutes)).sum()
        );
    }

    #[test]
    fn apply_rejects_a_two_level_drop() {
        let err = apply_adjustments(
            &revision(sample_plan()),
            &learner(),
            &[change(2, Action::Skip, 1, "too far")],
            &catalog(),
            NonZeroU16::new(20).expect("block"),
            &FixedClock::on(date(2026, 12, 7)),
        )
        .expect_err("rejected");
        assert_eq!(err, PlanError::AdjustmentRejected);
    }

    #[test]
    fn agent_source_round_trips_and_old_names_still_load() {
        assert_eq!(
            serde_json::to_string(&RevisionSource::Agent).expect("json"),
            "\"agent\""
        );
        let loaded: RevisionSource = serde_json::from_str("\"replan\"").expect("replan");
        assert_eq!(loaded, RevisionSource::Replan);
        let initial: RevisionSource = serde_json::from_str("\"initial\"").expect("initial");
        assert_eq!(initial, RevisionSource::Initial);
    }
}
