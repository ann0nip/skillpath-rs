//! Deterministic planning core: catalog, gap analysis, plan, revisions and diff.
//! Pure functions only. No IO.

mod catalog;
mod error;
mod types;

pub use catalog::{Catalog, DEFAULT_MINUTES, MAX_MINUTES, MIN_MINUTES};
pub use error::CatalogError;
pub use types::{
    Action, Availability, Goal, GoalSkill, Level, Origin, Prereq, PrereqKind, Profile,
    ProfileSkill, SkillId, SkillMeta, Strength, Transfer,
};
