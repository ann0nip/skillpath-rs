//! Deterministic planning core: catalog, gap analysis, plan, revisions and diff.
//! Pure functions only. No IO.

mod adjust;
mod catalog;
mod diff;
mod error;
mod gap;
mod plan;
mod revision;
mod types;

pub use adjust::{
    apply_adjustments, can_justify, check_adjustments, Adjustment, AdjustmentProblem,
    MIN_SOURCE_YEARS,
};
pub use catalog::{Catalog, DEFAULT_MINUTES, MAX_MINUTES, MIN_MINUTES};
pub use diff::{diff, PlanDiff, StepChange};
pub use error::{CatalogError, PlanError};
pub use gap::{gap, Gap, GapItem};
pub use plan::{
    blocks, duration_minutes, is_study_day, next_block, plan, plan_goal, render_reason,
    study_days_missed, Block, NextBlock, Plan, Reason, Step, DURATION_ROUND_MINUTES,
    LEARN_FACTOR_DENOMINATOR, LEARN_FACTOR_NUMERATOR, PARTIAL_LEARN_FACTOR_DENOMINATOR,
    PARTIAL_LEARN_FACTOR_NUMERATOR, REVIEW_FACTOR_DENOMINATOR, REVIEW_FACTOR_NUMERATOR,
    SKIP_MINUTES,
};
pub use revision::{
    complete_block, complete_step, initial_revision, local_date, missed_day_available, replan_goal,
    replan_missed_day, revision_diff, Clock, FixedClock, PlanRevision, RevisionLog, SystemClock,
};
pub use types::{
    Action, Availability, Goal, GoalId, GoalSkill, Level, Origin, Prereq, PrereqKind, Profile,
    ProfileSkill, RevisionId, RevisionSource, SkillId, SkillMeta, Strength, Transfer,
};
