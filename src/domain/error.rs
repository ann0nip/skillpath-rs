//! Failures from catalog validation and planning. Messages never include a path.

use super::types::{GoalId, RevisionId, SkillId};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum CatalogError {
    #[error("skills data is not valid JSON: {0}")]
    SkillsJson(#[source] serde_json::Error),

    #[error("skill metadata is not valid JSON: {0}")]
    MetaJson(#[source] serde_json::Error),

    #[error("goals data is not valid JSON: {0}")]
    GoalsJson(#[source] serde_json::Error),

    #[error("duplicate skill {0}")]
    DuplicateSkill(SkillId),

    #[error("skill {0} has an empty name")]
    EmptySkillName(SkillId),

    #[error("skill {0} lists itself as its parent")]
    SelfParent(SkillId),

    #[error("skill {skill} lists parent {parent}, which is not a skill")]
    MissingParent { skill: SkillId, parent: SkillId },

    #[error("parent links cycle through skill {0}")]
    ParentCycle(SkillId),

    #[error("duplicate metadata for skill {0}")]
    DuplicateMeta(SkillId),

    #[error("metadata refers to unknown skill {0}")]
    UnknownMetaSkill(SkillId),

    #[error("skill {skill} has minutes {minutes}, outside {min} to {max}")]
    MinutesOutOfRange {
        skill: SkillId,
        minutes: u16,
        min: u16,
        max: u16,
    },

    #[error("skill {skill} requires unknown skill {requires}")]
    UnknownPrereq { skill: SkillId, requires: SkillId },

    #[error("skill {skill} requires {requires} more than once")]
    DuplicatePrereq { skill: SkillId, requires: SkillId },

    #[error("skill {skill} transfers from unknown skill {from}")]
    UnknownTransfer { skill: SkillId, from: SkillId },

    #[error("skill {skill} transfers from {from} more than once")]
    DuplicateTransfer { skill: SkillId, from: SkillId },

    #[error("skill {skill} transfers from {from} without a reason")]
    EmptyTransferReason { skill: SkillId, from: SkillId },

    #[error("hard prerequisites cycle through skill {0}")]
    HardCycle(SkillId),

    #[error("a goal has an empty id")]
    EmptyGoalId,

    #[error("duplicate goal {0}")]
    DuplicateGoal(GoalId),

    #[error("goal {0} has an empty name")]
    EmptyGoalName(GoalId),

    #[error("goal {0} requires no skills")]
    EmptyGoal(GoalId),

    #[error("goal {goal} requires unknown skill {skill}")]
    UnknownGoalSkill { goal: GoalId, skill: SkillId },

    #[error("goal {goal} requires skill {skill} more than once")]
    DuplicateGoalSkill { goal: GoalId, skill: SkillId },

    #[error("skill {0} is reachable from a goal but has no curated metadata")]
    Uncurated(SkillId),
}

impl PartialEq for CatalogError {
    fn eq(&self, other: &Self) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
            && self.to_string() == other.to_string()
    }
}

impl Eq for CatalogError {}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum PlanError {
    #[error("unknown skill {0}")]
    UnknownSkill(SkillId),

    #[error("minutes per day must be at least 1")]
    NoDailyMinutes,

    #[error("days per week must be from 1 to 7")]
    BadDaysPerWeek,

    #[error("the schedule ran out of calendar days")]
    DateOverflow,

    #[error("the plan already starts after today")]
    PlanStartsAfterToday,

    #[error("today is not a study day")]
    NotAStudyDay,

    #[error("hard prerequisites cycle through skill {0}")]
    CyclicPrerequisites(SkillId),

    #[error("skill {0} is not a step in the plan")]
    StepNotInPlan(SkillId),

    #[error("skill {0} is already done")]
    AlreadyDone(SkillId),

    #[error("block {part} of skill {skill} is not the next block")]
    StaleBlock { skill: SkillId, part: u16 },

    #[error("revision {0} already exists")]
    DuplicateRevision(RevisionId),

    #[error("revision {0} breaks the parent chain")]
    BrokenRevisionChain(RevisionId),

    #[error("there is no revision to append to")]
    EmptyRevisionLog,

    #[error("an adjustment was rejected")]
    AdjustmentRejected,
}
