//! Deterministic planning core: catalog, gap analysis, plan, revisions and diff.
//! Pure functions only. No IO.

mod catalog;
mod error;
mod gap;
mod plan;
mod types;

pub use catalog::{Catalog, DEFAULT_MINUTES, MAX_MINUTES, MIN_MINUTES};
pub use error::{CatalogError, PlanError};
pub use gap::{gap, Gap, GapItem};
pub use plan::{
    blocks, duration_minutes, plan, plan_goal, Block, Plan, Step, DURATION_ROUND_MINUTES,
    LEARN_FACTOR_DENOMINATOR, LEARN_FACTOR_NUMERATOR, PARTIAL_LEARN_FACTOR_DENOMINATOR,
    PARTIAL_LEARN_FACTOR_NUMERATOR, REVIEW_FACTOR_DENOMINATOR, REVIEW_FACTOR_NUMERATOR,
    SKIP_MINUTES,
};
pub use types::{
    Action, Availability, Goal, GoalSkill, Level, Origin, Prereq, PrereqKind, Profile,
    ProfileSkill, SkillId, SkillMeta, Strength, Transfer,
};
