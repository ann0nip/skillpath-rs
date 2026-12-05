//! Identifiers and the enums the planner shares.

use serde::{Deserialize, Serialize};
use std::fmt;

/// A skill id from `skills.json`. The starter kit uses numbers, so this is a
/// `u32`, not the string the design sketch showed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SkillId(pub u32);

impl fmt::Display for SkillId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// How well someone knows a skill, from least to most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    None,
    Aware,
    Working,
    Fluent,
}

impl Level {
    /// Working or better counts as knowing a skill, for transfers and prerequisites.
    pub fn is_known(self) -> bool {
        self >= Self::Working
    }
}

/// What the learner does with a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Skip,
    Review,
    Learn,
}

/// Identity of one stored plan. Append-only: a new revision gets a new id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct RevisionId(pub u64);

impl fmt::Display for RevisionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Why a revision was created.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RevisionSource {
    Initial,
    Replan,
    Argue,
    Recovery,
    UserEdit,
}

/// Where a profile field came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Llm,
    Rules,
    User,
}

/// Hard prerequisites order the plan. Soft ones do not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrereqKind {
    Hard,
    Soft,
}

/// How much a known skill carries over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Strength {
    Full,
    Partial,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prereq {
    pub id: SkillId,
    pub kind: PrereqKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transfer {
    pub from: SkillId,
    pub strength: Strength,
    pub why: String,
}

/// Curated cost, prerequisites, and transfers for one skill.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkillMeta {
    pub id: SkillId,
    pub minutes: u16,
    pub requires: Vec<Prereq>,
    pub transfers_from: Vec<Transfer>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GoalSkill {
    pub skill_id: SkillId,
    pub level: Level,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Goal {
    pub id: String,
    pub name: String,
    pub required: Vec<GoalSkill>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileSkill {
    pub skill_id: SkillId,
    pub level: Level,
    /// Informational only. The planner ignores it.
    pub years: Option<u16>,
    pub origin: Origin,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Availability {
    pub minutes_per_day: u16,
    /// How many days of each Monday-first week are study days.
    /// 5 is Monday through Friday. 7 is every day. 1 is Monday only.
    pub days_per_week: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub skills: Vec<ProfileSkill>,
    pub availability: Availability,
}

impl Profile {
    /// The strongest listed level, or [`Level::None`] when the skill is absent.
    pub fn level(&self, id: SkillId) -> Level {
        self.skills
            .iter()
            .filter(|skill| skill.skill_id == id)
            .map(|skill| skill.level)
            .max()
            .unwrap_or(Level::None)
    }
}
